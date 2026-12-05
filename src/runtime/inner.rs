use crate::domain::{Aggregate, Ref, Services};
use crate::domain::{Transition, Trigger};
use crate::model::{FoldFn, PolicyRun, World};
use crate::time::Timestamp;
use crate::value::{Opaque, tag_of};
use std::rc::Rc;

use super::{
    AnyStream, Effects, Inner, LocalFut, Scheduled, Shared, Stream, Task, TaskKind, TaskState,
    Violation,
};

impl Inner {
    pub(super) fn next(&mut self) -> u64 {
        self.counter += 1;
        self.counter
    }

    pub(super) fn shared(&self) -> Shared {
        self.me
            .upgrade()
            .expect("the runtime is alive while it runs")
    }

    pub(super) fn touch(&mut self, what: String) {
        if !self.touched.contains(&what) {
            self.touched.push(what);
        }
    }

    pub fn stream(&self, name: &str) -> Option<&dyn AnyStream> {
        self.index.get(name).map(|at| &*self.streams[*at])
    }

    pub fn stream_at(&self, name: &str) -> Option<usize> {
        self.index.get(name).copied()
    }

    pub(super) fn typed<A: Aggregate>(&self, id: &str) -> Option<&Stream<A>> {
        self.stream(&format!("{}/{id}", A::NAME))?
            .as_any()
            .downcast_ref()
    }

    pub fn state_of<A: Aggregate>(&self, id: &str) -> A::State {
        self.typed::<A>(id)
            .map_or_else(A::State::default, |stream| stream.state.clone())
    }

    pub(super) fn typed_mut<A: Aggregate>(&mut self, at: usize) -> &mut Stream<A> {
        self.streams[at]
            .as_any_mut()
            .downcast_mut()
            .unwrap_or_else(|| panic!("two aggregates are named {}", A::NAME))
    }

    /// Hold a stream's state, after a commit, against its aggregate's rules.
    pub(super) fn hold_rules<A: Aggregate>(
        &mut self,
        at: usize,
        before: Option<&A::State>,
        transitions: &[Transition<A::State>],
    ) {
        let invariants = A::invariants();
        let name = format!("{}/{}", A::NAME, self.streams[at].id());
        let after = self.typed_mut::<A>(at).state.clone();
        let mut check = |rule: &str, holds: bool, detail: &dyn Fn() -> String| {
            let rule = format!("{}.{rule}", A::NAME);
            if !holds {
                self.violations.push(Violation {
                    rule: rule.clone(),
                    detail: detail(),
                });
            }
            *self.seen.entry(rule).or_default() += 1;
        };
        for rule in &invariants {
            check(rule.name, (rule.holds)(&after), &|| {
                format!("{name} is {after:?}")
            });
        }
        for rule in transitions {
            let before = before.expect("kept for the transitions");
            check(rule.name, (rule.holds)(before, &after), &|| {
                format!("{name} went from {before:?} to {after:?}")
            });
        }
    }

    /// Record events on a stream: fold them into its state and the views, and
    /// (unless they are history) queue the policies that react to them.
    pub fn commit<A: Aggregate>(
        &mut self,
        id: &str,
        events: Vec<A::Event>,
        command_id: &str,
        deliver: bool,
    ) {
        let model = self.model.clone();
        let source = Ref::<A>::new(id);
        let name = source.stream();
        let at = if let Some(at) = self.index.get(&name) {
            *at
        } else {
            self.streams.push(Box::new(Stream::<A> {
                id: id.to_string(),
                state: A::State::default(),
                events: Vec::new(),
                command_ids: Vec::new(),
            }));
            self.index.insert(name.clone(), self.streams.len() - 1);
            self.streams.len() - 1
        };
        let transitions = A::transitions();
        let before = (!transitions.is_empty()).then(|| self.typed_mut::<A>(at).state.clone());
        for event in events {
            let seq = {
                let stream = self.typed_mut::<A>(at);
                stream.state = A::evolve(std::mem::take(&mut stream.state), &event);
                stream.events.len() as u64 + 1
            };
            for view in &model.views {
                let Some(fold) = view.sources.get(A::NAME) else {
                    continue;
                };
                let fold = fold
                    .downcast_ref::<FoldFn<A>>()
                    .unwrap_or_else(|| panic!("two aggregates are named {}", A::NAME));
                fold(&mut self.views, &source, &event);
                self.touch(format!("view {}", view.name));
            }
            for policy in &model.policies {
                if !deliver || policy.source != A::NAME {
                    continue;
                }
                let run = policy
                    .run
                    .downcast_ref::<PolicyRun<A>>()
                    .unwrap_or_else(|| panic!("two aggregates are named {}", A::NAME));
                if !(run.reacts)(&event) {
                    continue;
                }
                let base = format!("policy {} ← {} ({name}#{seq})", policy.name, tag_of(&event));
                let cx = Effects::new(self.shared(), Services::default(), &base, None);
                let react = run.react.clone();
                let trigger = Trigger {
                    source: source.clone(),
                    event: event.clone(),
                    seq,
                    at: Timestamp(self.now),
                };
                self.spawn(
                    base,
                    Some(format!("{}|{name}", policy.name)),
                    TaskKind::Policy,
                    Box::new(move || react(cx, trigger)),
                );
            }
            let stream = self.typed_mut::<A>(at);
            stream.events.push(event);
            stream.command_ids.push(command_id.to_string());
            let recorded = stream.events.len() - 1;
            self.commits.push((at, recorded));
        }
        self.hold_rules::<A>(at, before.as_ref(), &transitions);
        self.touch(name);
    }

    pub fn spawn(
        &mut self,
        base: String,
        serial: Option<String>,
        kind: TaskKind,
        start: Box<dyn FnOnce() -> LocalFut>,
    ) -> u64 {
        let id = self.next();
        let ticket = self.next();
        self.tasks.push(Task {
            id,
            label: base.clone(),
            base,
            serial,
            ticket,
            state: TaskState::Ready,
            kind,
            unit: 0,
            wake_at: None,
            signal: None,
            fut: None,
            start: Some(start),
        });
        id
    }

    /// Let a task that waits for the story run again.
    pub fn wake(&mut self, id: u64) {
        let ticket = self.next();
        if let Some(task) = self.tasks.iter_mut().find(|task| task.id == id) {
            task.state = TaskState::Ready;
            task.ticket = ticket;
            task.wake_at = None;
            task.signal = None;
        }
    }

    /// Complete a signal a saga run waits for (or will).
    pub fn signal(&mut self, saga: &str, key: &str, signal: &str, value: Rc<dyn Opaque>) {
        self.signals.insert(
            (saga.to_string(), key.to_string(), signal.to_string()),
            value,
        );
        let waiting: Vec<u64> = self
            .tasks
            .iter()
            .filter(|task| {
                task.state == TaskState::Parked
                    && task.signal.as_deref() == Some(signal)
                    && matches!(&task.kind, TaskKind::Saga { name, key: k } if name == saga && k == key)
            })
            .map(|task| task.id)
            .collect();
        for id in waiting {
            self.wake(id);
        }
    }

    /// The earliest moment a scheduled command or a sleeping task is due, if any.
    pub fn next_due(&self) -> Option<i64> {
        let sleeping = self
            .tasks
            .iter()
            .filter(|task| task.state == TaskState::Parked)
            .filter_map(|task| task.wake_at);
        self.scheduled.iter().map(|s| s.at).chain(sleeping).min()
    }

    /// Queue the scheduled commands that are due, and wake the tasks whose wait is over.
    pub(super) fn fire_due(&mut self) {
        let now = self.now;
        let mut due: Vec<Scheduled> = Vec::new();
        let mut at = 0;
        while at < self.scheduled.len() {
            if self.scheduled[at].at <= now {
                due.push(self.scheduled.remove(at));
            } else {
                at += 1;
            }
        }
        due.sort_by_key(|s| (s.at, s.order));
        for s in due {
            self.spawn(
                format!("scheduled {}", s.name),
                None,
                TaskKind::Scheduled,
                s.start,
            );
        }
        let mut awake: Vec<(i64, u64)> = self
            .tasks
            .iter()
            .filter(|task| {
                task.state == TaskState::Parked && task.wake_at.is_some_and(|at| at <= now)
            })
            .map(|task| (task.wake_at.unwrap_or(0), task.id))
            .collect();
        awake.sort_unstable();
        for (_, id) in awake {
            self.wake(id);
        }
    }

    /// The tasks that can run now, in the order they were queued.
    pub(super) fn ready(&self) -> Vec<(u64, String)> {
        let mut ready: Vec<&Task> = self
            .tasks
            .iter()
            .filter(|task| task.state == TaskState::Ready)
            .filter(|task| match &task.serial {
                Some(key) => !self
                    .tasks
                    .iter()
                    .any(|other| other.id < task.id && other.serial.as_ref() == Some(key)),
                None => true,
            })
            .collect();
        ready.sort_by_key(|task| task.ticket);
        ready
            .into_iter()
            .map(|task| (task.id, task.label.clone()))
            .collect()
    }

    pub fn world(&self) -> World<'_> {
        World { inner: self }
    }
}

impl Inner {
    /// The task being polled. A future of [`Effects`] is only ever polled by the runtime.
    pub(super) fn running(&self) -> u64 {
        self.current
            .expect("Effects are used from a policy or a saga the model runs")
    }
}
