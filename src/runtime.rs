//! The in-memory host a story runs a model on: event streams, views, and the
//! policies and sagas as tasks it runs one unit at a time, in an order the
//! story picks.

use crate::domain::{
    Aggregate, Command, Cx, Handles, Operation, Receipt, Ref, Saga, Services, Signal, View,
};
use crate::model::{ModelDef, World};
use crate::time::Timestamp;
use crate::value::{Erased, short_type_name, to_json};
use serde_json::Value;
use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::rc::{Rc, Weak};
use std::task::{Context, Poll};
use std::time::Duration;

pub(crate) type Shared = Rc<RefCell<Inner>>;
pub(crate) type LocalFut = Pin<Box<dyn Future<Output = ()>>>;
pub(crate) type Adapter<O> = Box<
    dyn Fn(
        O,
    ) -> Pin<
        Box<dyn Future<Output = Result<<O as Operation>::Output, <O as Operation>::Error>>>,
    >,
>;

/// Which external operations a story answers itself, and the adapters of the others.
#[derive(Clone, Default)]
pub(crate) struct Wiring {
    pub stubbed: HashSet<(&'static str, &'static str)>,
    pub adapters: HashMap<TypeId, Rc<dyn Any>>,
}

pub(crate) struct StoredEvent {
    pub tag: String,
    pub json: Value,
    pub command_id: String,
}

pub(crate) struct StreamData {
    pub aggregate: &'static str,
    pub id: String,
    pub events: Vec<StoredEvent>,
    pub state: Box<dyn Any>,
}

/// What a task said as its poll returned `Pending`. Nothing said: it waits on the outside world.
pub(crate) enum Note {
    /// It is about to do this, and waits for its turn.
    Yielded(String),
    /// It waits for the story: an answer, a signal, or the clock.
    Parked {
        wake_at: Option<i64>,
        signal: Option<String>,
    },
    Died(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TaskState {
    Ready,
    Parked,
    External,
}

pub(crate) enum TaskKind {
    Policy,
    Saga { name: String, key: String },
    Scheduled,
}

pub(crate) struct Task {
    pub id: u64,
    pub base: String,
    pub label: String,
    /// Tasks with the same key run one at a time, in the order they were queued.
    pub serial: Option<String>,
    pub ticket: u64,
    pub state: TaskState,
    pub kind: TaskKind,
    pub unit: u32,
    pub wake_at: Option<i64>,
    pub signal: Option<String>,
    fut: Option<LocalFut>,
    start: Option<Box<dyn FnOnce() -> LocalFut>>,
}

#[derive(Clone)]
pub(crate) enum Answer {
    Success(Rc<dyn Any>),
    Failure(Rc<dyn Any>),
    Die(String),
}

pub(crate) struct PendingCall {
    pub system: &'static str,
    pub op: &'static str,
    pub args: Value,
    pub slot: Rc<RefCell<Option<Answer>>>,
    pub task: u64,
    pub tag: Option<String>,
    pub expected: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum ExitJson {
    Success(Value),
    Failure(Value),
}

pub(crate) struct ObservedCall {
    pub id: u64,
    pub system: &'static str,
    pub op: &'static str,
    pub args: Value,
    pub exit: Option<ExitJson>,
    pub tag: Option<String>,
    pub expected: bool,
}

pub(crate) struct Scheduled {
    pub at: i64,
    pub name: String,
    pub order: u64,
    start: Box<dyn FnOnce() -> LocalFut>,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum RunStatus {
    Running,
    Completed(Value),
    Rejected(Value),
    Died(String),
}

pub(crate) struct Death {
    pub saga: String,
    pub key: String,
    pub defect: String,
}

/// A rule of an aggregate that a commit broke.
#[derive(Clone, Debug)]
pub(crate) struct Violation {
    pub rule: String,
    pub detail: String,
}

pub(crate) struct Inner {
    me: Weak<RefCell<Inner>>,
    pub model: Rc<ModelDef>,
    pub wiring: Rc<Wiring>,
    pub now: i64,
    pub streams: Vec<StreamData>,
    index: HashMap<String, usize>,
    /// Every committed event, in order: its stream and its index there.
    pub commits: Vec<(usize, usize)>,
    pub views: BTreeMap<(&'static str, String), Box<dyn Any>>,
    pub tasks: Vec<Task>,
    counter: u64,
    note: Option<Note>,
    touched: Vec<String>,
    pub calls: Vec<PendingCall>,
    pub observed: Vec<ObservedCall>,
    pub scheduled: Vec<Scheduled>,
    pub sagas: BTreeMap<(String, String), RunStatus>,
    pub signals: HashMap<(String, String, String), Value>,
    pub deaths: Vec<Death>,
    pub failures: Vec<String>,
    pub violations: Vec<Violation>,
    /// How many times each of the aggregates' rules was looked at.
    pub seen: HashMap<String, usize>,
}

pub(crate) fn new_runtime(model: Rc<ModelDef>, wiring: Rc<Wiring>, now: i64) -> Shared {
    Rc::new_cyclic(|me| {
        RefCell::new(Inner {
            me: me.clone(),
            model,
            wiring,
            now,
            streams: Vec::new(),
            index: HashMap::new(),
            commits: Vec::new(),
            views: BTreeMap::new(),
            tasks: Vec::new(),
            counter: 0,
            note: None,
            touched: Vec::new(),
            calls: Vec::new(),
            observed: Vec::new(),
            scheduled: Vec::new(),
            sagas: BTreeMap::new(),
            signals: HashMap::new(),
            deaths: Vec::new(),
            failures: Vec::new(),
            violations: Vec::new(),
            seen: HashMap::new(),
        })
    })
}

impl Inner {
    fn next(&mut self) -> u64 {
        self.counter += 1;
        self.counter
    }

    fn shared(&self) -> Shared {
        self.me
            .upgrade()
            .expect("the runtime is alive while it runs")
    }

    fn touch(&mut self, what: String) {
        if !self.touched.contains(&what) {
            self.touched.push(what);
        }
    }

    pub fn stream(&self, name: &str) -> Option<&StreamData> {
        self.index.get(name).map(|at| &self.streams[*at])
    }

    pub fn stream_at(&self, name: &str) -> Option<usize> {
        self.index.get(name).copied()
    }

    pub fn state_of<A: Aggregate>(&self, id: &str) -> A::State {
        self.stream(&format!("{}/{id}", A::NAME))
            .and_then(|stream| stream.state.downcast_ref::<A::State>())
            .cloned()
            .unwrap_or_default()
    }

    /// Record events on a stream: fold them into its state and the views, and
    /// (unless they are history) queue the policies that react to them.
    pub fn commit(
        &mut self,
        aggregate: &'static str,
        id: &str,
        events: &[Erased],
        command_id: &str,
        deliver: bool,
    ) {
        let model = self.model.clone();
        let def = model.aggregate(aggregate).expect("checked before a commit");
        let name = format!("{aggregate}/{id}");
        let at = if let Some(at) = self.index.get(&name) {
            *at
        } else {
            self.streams.push(StreamData {
                aggregate,
                id: id.to_string(),
                events: Vec::new(),
                state: (def.initial)(),
            });
            self.index.insert(name.clone(), self.streams.len() - 1);
            self.streams.len() - 1
        };
        let ruled = !def.invariants.is_empty() || !def.transitions.is_empty();
        let before = ruled.then(|| (def.clone_state)(self.streams[at].state.as_ref()));
        for event in events {
            let stream = &mut self.streams[at];
            (def.apply)(&mut stream.state, event.any.as_ref());
            let seq = stream.events.len() as u64 + 1;
            stream.events.push(StoredEvent {
                tag: event.tag.clone(),
                json: event.json.clone(),
                command_id: command_id.to_string(),
            });
            self.commits.push((at, stream.events.len() - 1));
            for view in &model.views {
                let Some(source) = view.sources.get(aggregate) else {
                    continue;
                };
                for key in (source.keys)(id, event.any.as_ref()) {
                    let state = self
                        .views
                        .entry((view.name, key))
                        .or_insert_with(|| (view.initial)());
                    (source.fold)(state, id, event.any.as_ref());
                }
                self.touch(format!("view {}", view.name));
            }
            if !deliver {
                continue;
            }
            for policy in &model.policies {
                if policy.source != aggregate || !(policy.reacts)(event.any.as_ref()) {
                    continue;
                }
                let base = format!("policy {} ← {} ({name}#{seq})", policy.name, event.tag);
                let cx = Effects::new(self.shared(), Services::default(), &base, None);
                let (run, any, id, now) = (
                    policy.run.clone(),
                    event.any.clone(),
                    id.to_string(),
                    Timestamp(self.now),
                );
                self.spawn(
                    base,
                    Some(format!("{}|{name}", policy.name)),
                    TaskKind::Policy,
                    Box::new(move || run(cx, id, any, seq, now)),
                );
            }
        }
        if let Some(before) = before {
            let after = self.streams[at].state.as_ref();
            for (rule, holds) in &def.invariants {
                let rule = format!("{aggregate}.{rule}");
                *self.seen.entry(rule.clone()).or_default() += 1;
                if !holds(after) {
                    self.violations.push(Violation {
                        rule,
                        detail: format!("{name} is {}", (def.state_json)(after)),
                    });
                }
            }
            for (rule, holds) in &def.transitions {
                let rule = format!("{aggregate}.{rule}");
                *self.seen.entry(rule.clone()).or_default() += 1;
                if !holds(before.as_ref(), after) {
                    self.violations.push(Violation {
                        rule,
                        detail: format!(
                            "{name} went from {} to {}",
                            (def.state_json)(before.as_ref()),
                            (def.state_json)(after)
                        ),
                    });
                }
            }
        }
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
    pub fn signal(&mut self, saga: &str, key: &str, signal: &str, value: Value) {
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
    fn fire_due(&mut self) {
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
    fn ready(&self) -> Vec<(u64, String)> {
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

/// Picks which ready writer runs next, and learns what each one touched.
pub(crate) trait Scheduler {
    /// Called only when more than one is ready: the index of the one to run.
    fn choose(&mut self, ready: &[String]) -> usize;
    fn ran(&mut self, label: &str, touched: &[String]);
}

/// Runs the first ready writer, in the order they were queued.
pub(crate) struct InOrder;
impl Scheduler for InOrder {
    fn choose(&mut self, _: &[String]) -> usize {
        0
    }
    fn ran(&mut self, _: &str, _: &[String]) {}
}

/// Run one task until it ends, yields its turn, or waits.
fn run_unit(rt: &Shared, id: u64, cx: &mut Context<'_>) -> (String, Vec<String>) {
    let (fut, start, label) = {
        let mut inner = rt.borrow_mut();
        inner.note = None;
        inner.touched.clear();
        let task = inner
            .tasks
            .iter_mut()
            .find(|task| task.id == id)
            .expect("a queued task");
        (task.fut.take(), task.start.take(), task.label.clone())
    };
    let mut fut = fut.unwrap_or_else(|| (start.expect("a task not started has its start"))());
    let poll = fut.as_mut().poll(cx);
    let mut dropped = None;
    let touched = {
        let mut inner = rt.borrow_mut();
        let note = inner.note.take();
        let touched = std::mem::take(&mut inner.touched);
        let at = inner
            .tasks
            .iter()
            .position(|task| task.id == id)
            .expect("a queued task");
        match (poll, note) {
            (Poll::Ready(()), _) => {
                inner.tasks.remove(at);
                dropped = Some(fut);
            }
            (Poll::Pending, Some(Note::Yielded(what))) => {
                let ticket = inner.next();
                let task = &mut inner.tasks[at];
                task.fut = Some(fut);
                task.state = TaskState::Ready;
                task.ticket = ticket;
                task.unit += 1;
                task.label = if task.unit > 1 {
                    format!("{} → {what} (step {})", task.base, task.unit)
                } else {
                    format!("{} → {what}", task.base)
                };
            }
            (Poll::Pending, Some(Note::Parked { wake_at, signal })) => {
                let task = &mut inner.tasks[at];
                task.fut = Some(fut);
                task.state = TaskState::Parked;
                task.wake_at = wake_at;
                task.signal = signal;
            }
            (Poll::Pending, Some(Note::Died(defect))) => {
                let task = inner.tasks.remove(at);
                inner.calls.retain(|call| call.task != id);
                match task.kind {
                    TaskKind::Saga { name, key } => {
                        inner
                            .sagas
                            .insert((name.clone(), key.clone()), RunStatus::Died(defect.clone()));
                        inner.deaths.push(Death {
                            saga: name,
                            key,
                            defect,
                        });
                    }
                    _ => inner.failures.push(format!("{} died: {defect}", task.base)),
                }
                dropped = Some(fut);
            }
            (Poll::Pending, None) => {
                let task = &mut inner.tasks[at];
                task.fut = Some(fut);
                task.state = TaskState::External;
            }
        }
        touched
    };
    drop(dropped);
    (label, touched)
}

/// Run the model until it settles: every policy, saga and scheduled command
/// that can run has run, and each one left either ended or waits for the story.
pub(crate) fn drive(
    rt: &Shared,
    scheduler: &RefCell<dyn Scheduler + '_>,
    cx: &mut Context<'_>,
) -> Poll<Result<(), String>> {
    for _ in 0..10_000 {
        let ready = {
            let mut inner = rt.borrow_mut();
            inner.fire_due();
            inner.ready()
        };
        if ready.is_empty() {
            // Real calls take real time: wait for them instead of spinning.
            let waiting: Vec<u64> = rt
                .borrow()
                .tasks
                .iter()
                .filter(|task| task.state == TaskState::External)
                .map(|task| task.id)
                .collect();
            if waiting.is_empty() {
                let inner = rt.borrow();
                return Poll::Ready(match inner.failures.first() {
                    Some(failure) => Err(format!("a policy failed: {failure}")),
                    None => Ok(()),
                });
            }
            let mut progressed = false;
            for id in waiting {
                let (label, touched) = run_unit(rt, id, cx);
                scheduler.borrow_mut().ran(&label, &touched);
                progressed |= !rt
                    .borrow()
                    .tasks
                    .iter()
                    .any(|task| task.id == id && task.state == TaskState::External);
            }
            if !progressed {
                return Poll::Pending;
            }
            continue;
        }
        let labels: Vec<String> = ready.iter().map(|(_, label)| label.clone()).collect();
        let choice = if ready.len() > 1 {
            scheduler.borrow_mut().choose(&labels).min(ready.len() - 1)
        } else {
            0
        };
        let (label, touched) = run_unit(rt, ready[choice].0, cx);
        scheduler.borrow_mut().ran(&label, &touched);
    }
    Poll::Ready(Err(
        "the domain did not settle (a policy or a saga is looping?)".to_string(),
    ))
}

/// Why a command could not be decided at all.
pub(crate) fn undefined<C: Command>(model: &ModelDef) -> Option<String> {
    let aggregate = <C::Aggregate as Aggregate>::NAME;
    model.aggregate(aggregate).is_none().then(|| {
        format!(
            "the model {} has no aggregate {aggregate} to decide {}",
            model.name,
            short_type_name::<C>()
        )
    })
}

/// Decide a command on its instance and record what it decided.
pub(crate) fn dispatch<C: Command>(
    rt: &Shared,
    command: &C,
    command_id: &str,
    services: &Services,
) -> Result<Result<Receipt<C::Reply>, C::Rejection>, String> {
    let aggregate = <C::Aggregate as Aggregate>::NAME;
    let id = command.target();
    let (state, now) = {
        let mut inner = rt.borrow_mut();
        if let Some(problem) = undefined::<C>(&inner.model) {
            return Err(problem);
        }
        inner.touch(format!("{aggregate}/{id}"));
        (inner.state_of::<C::Aggregate>(&id), Timestamp(inner.now))
    };
    let events = match <C::Aggregate as Handles<C>>::decide(&state, command, &Cx { now, services })
    {
        Ok(events) => events,
        Err(rejection) => return Ok(Err(rejection)),
    };
    let erased: Vec<Erased> = events.iter().map(Erased::of).collect();
    let mut inner = rt.borrow_mut();
    inner.commit(aggregate, &id, &erased, command_id, true);
    let after = inner.state_of::<C::Aggregate>(&id);
    let stream = format!("{aggregate}/{id}");
    let version = inner.stream(&stream).map_or(0, |s| s.events.len() as u64);
    drop(inner);
    Ok(Ok(Receipt {
        reply: <C::Aggregate as Handles<C>>::reply(&after, command),
        stream,
        version,
    }))
}

/// Return `Pending` once, saying why.
async fn pause(rt: &Shared, note: Note) {
    let mut note = Some(note);
    poll_fn(|_| match note.take() {
        Some(note) => {
            rt.borrow_mut().note = Some(note);
            Poll::Pending
        }
        None => Poll::Ready(()),
    })
    .await;
}

/// End the task with a defect.
async fn die<T>(rt: &Shared, defect: String) -> T {
    loop {
        pause(rt, Note::Died(defect.clone())).await;
    }
}

/// What a policy or a saga acts through: it sends commands, calls external
/// systems, reads the model, starts sagas and waits. Cheap to clone.
#[derive(Clone)]
pub struct Effects {
    rt: Shared,
    services: Services,
    id_base: Rc<str>,
    sent: Rc<Cell<u32>>,
    /// The saga run it belongs to, if any.
    run: Option<Rc<(String, String)>>,
}

impl Effects {
    pub(crate) fn new(
        rt: Shared,
        services: Services,
        id_base: &str,
        run: Option<(String, String)>,
    ) -> Self {
        Effects {
            rt,
            services,
            id_base: id_base.into(),
            sent: Rc::new(Cell::new(0)),
            run: run.map(Rc::new),
        }
    }

    pub(crate) fn runtime(&self) -> Shared {
        self.rt.clone()
    }

    /// The time on the model's clock.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        Timestamp(self.rt.borrow().now)
    }

    /// These effects, with a service provided to the commands sent through
    /// them: what a command's middleware would provide for a caller.
    #[must_use]
    pub fn with<T: 'static>(&self, service: T) -> Effects {
        Effects {
            services: self.services.clone().with(service),
            ..self.clone()
        }
    }

    /// Send a command: its reply, or the rejection it was refused with.
    ///
    /// # Errors
    /// The rejection the command was refused with.
    pub async fn send<C: Command>(&self, command: C) -> Result<Receipt<C::Reply>, C::Rejection> {
        // Each command is a turn of its own, so a story can order it among the others.
        pause(&self.rt, Note::Yielded(short_type_name::<C>().to_string())).await;
        self.sent.set(self.sent.get() + 1);
        let command_id = format!("{}:{}", self.id_base, self.sent.get());
        match dispatch(&self.rt, &command, &command_id, &self.services) {
            Ok(outcome) => outcome,
            Err(problem) => die(&self.rt, problem).await,
        }
    }

    /// Send a command when the clock reaches `at`. Scheduling the same
    /// command type for the same instance again replaces the earlier one.
    pub fn schedule_at<C: Command>(&self, at: Timestamp, command: C) {
        let name = format!(
            "{} ({}/{})",
            short_type_name::<C>(),
            <C::Aggregate as Aggregate>::NAME,
            command.target()
        );
        let mut inner = self.rt.borrow_mut();
        inner.scheduled.retain(|s| s.name != name);
        let order = inner.next();
        let cx = Effects {
            id_base: format!("scheduled {name} @{}", at.0).into(),
            sent: Rc::new(Cell::new(0)),
            run: None,
            ..self.clone()
        };
        inner.scheduled.push(Scheduled {
            at: at.0,
            name,
            order,
            start: Box::new(move || {
                Box::pin(async move {
                    // A scheduled command that is refused has nothing left to do.
                    let _ = cx.send(command).await;
                })
            }),
        });
    }

    /// Send a command once `after` has passed on the clock.
    pub fn schedule_in<C: Command>(&self, after: Duration, command: C) {
        self.schedule_at(self.now() + after, command);
    }

    /// Cancel a scheduled command; `false` when none was waiting.
    #[must_use]
    pub fn unschedule<C: Command>(&self, instance: &Ref<C::Aggregate>) -> bool {
        let name = format!("{} ({})", short_type_name::<C>(), instance.stream());
        let mut inner = self.rt.borrow_mut();
        let before = inner.scheduled.len();
        inner.scheduled.retain(|s| s.name != name);
        inner.scheduled.len() < before
    }

    /// An aggregate instance's state now.
    #[must_use]
    pub fn state<A: Aggregate>(&self, instance: &Ref<A>) -> A::State {
        let mut inner = self.rt.borrow_mut();
        inner.touch(instance.stream());
        inner.state_of::<A>(instance.id())
    }

    /// One key of a view now, if any event reached it.
    #[must_use]
    pub fn view<V: View>(&self, key: &str) -> Option<V::State> {
        let mut inner = self.rt.borrow_mut();
        inner.touch(format!("view {}", V::NAME));
        inner.world().view::<V>(key)
    }

    /// Call an external system. A story answers the call when the operation
    /// is stubbed, and runs its adapter otherwise.
    ///
    /// # Errors
    /// The error the system refused with.
    ///
    /// # Panics
    /// When a story registered the adapter of another operation under this one.
    pub async fn call<O: Operation>(&self, operation: O) -> Result<O::Output, O::Error> {
        let args = to_json(&operation);
        let (stubbed, adapter) = {
            let inner = self.rt.borrow();
            (
                inner.wiring.stubbed.contains(&(O::SYSTEM, O::NAME)),
                inner.wiring.adapters.get(&TypeId::of::<O>()).cloned(),
            )
        };
        if stubbed {
            let slot = Rc::new(RefCell::new(None));
            {
                let mut inner = self.rt.borrow_mut();
                let task = inner.running();
                inner.calls.push(PendingCall {
                    system: O::SYSTEM,
                    op: O::NAME,
                    args,
                    slot: slot.clone(),
                    task,
                    tag: None,
                    expected: false,
                });
            }
            loop {
                let answer = slot.borrow_mut().take();
                match answer {
                    Some(Answer::Success(value)) => {
                        return Ok(value
                            .downcast_ref::<O::Output>()
                            .expect("an answer of the operation's type")
                            .clone());
                    }
                    Some(Answer::Failure(error)) => {
                        return Err(error
                            .downcast_ref::<O::Error>()
                            .expect("an error of the operation's type")
                            .clone());
                    }
                    Some(Answer::Die(defect)) => return die(&self.rt, defect).await,
                    None => {
                        pause(
                            &self.rt,
                            Note::Parked {
                                wake_at: None,
                                signal: None,
                            },
                        )
                        .await;
                    }
                }
            }
        }
        let Some(adapter) = adapter else {
            let problem = format!(
                "{}.{} is called, and the story neither stubs it nor has an adapter for it",
                O::SYSTEM,
                O::NAME
            );
            return die(&self.rt, problem).await;
        };
        let adapter = adapter.downcast::<Adapter<O>>().unwrap_or_else(|_| {
            panic!(
                "the adapter of {}.{} is of another operation",
                O::SYSTEM,
                O::NAME
            )
        });
        let id = {
            let mut inner = self.rt.borrow_mut();
            let id = inner.next();
            inner.observed.push(ObservedCall {
                id,
                system: O::SYSTEM,
                op: O::NAME,
                args,
                exit: None,
                tag: None,
                expected: false,
            });
            id
        };
        let result = adapter(operation).await;
        let exit = match &result {
            Ok(value) => ExitJson::Success(to_json(value)),
            Err(error) => ExitJson::Failure(to_json(error)),
        };
        if let Some(call) = self
            .rt
            .borrow_mut()
            .observed
            .iter_mut()
            .find(|call| call.id == id)
        {
            call.exit = Some(exit);
        }
        result
    }

    /// Start a saga run, or do nothing when a run with this key was already started.
    ///
    /// # Panics
    /// When the saga is not one of the model's.
    pub fn start<S: Saga>(&self, key: impl Into<String>, input: S::Input) {
        let key = key.into();
        let mut inner = self.rt.borrow_mut();
        let Some(def) = inner.model.saga(S::NAME) else {
            panic!("the model {} has no saga {}", inner.model.name, S::NAME);
        };
        let run = (S::NAME.to_string(), key.clone());
        if inner.sagas.contains_key(&run) {
            return;
        }
        inner.sagas.insert(run.clone(), RunStatus::Running);
        let base = format!("saga {}/{key}", S::NAME);
        let cx = Effects::new(self.rt.clone(), self.services.clone(), &base, Some(run));
        let start = def.start.clone();
        let input: Box<dyn Any> = Box::new(input);
        inner.spawn(
            base,
            None,
            TaskKind::Saga {
                name: S::NAME.to_string(),
                key: key.clone(),
            },
            Box::new(move || start(cx, key, input)),
        );
    }

    /// Wait until this much time has passed on the clock.
    pub async fn sleep(&self, duration: Duration) {
        let deadline = (self.now() + duration).0;
        while self.rt.borrow().now < deadline {
            pause(
                &self.rt,
                Note::Parked {
                    wake_at: Some(deadline),
                    signal: None,
                },
            )
            .await;
        }
    }

    async fn await_signal<S: Signal>(&self, deadline: Option<i64>) -> Option<S::Value> {
        let Some(run) = self.run.clone() else {
            return die(
                &self.rt,
                format!("{} is waited for outside a saga run", S::NAME),
            )
            .await;
        };
        let key = (run.0.clone(), run.1.clone(), S::NAME.to_string());
        loop {
            let found = self.rt.borrow().signals.get(&key).cloned();
            if let Some(value) = found {
                return match serde_json::from_value(value) {
                    Ok(value) => Some(value),
                    Err(error) => {
                        die(
                            &self.rt,
                            format!(
                                "the signal {} was given a value it refuses: {error}",
                                S::NAME
                            ),
                        )
                        .await
                    }
                };
            }
            if deadline.is_some_and(|at| self.rt.borrow().now >= at) {
                return None;
            }
            pause(
                &self.rt,
                Note::Parked {
                    wake_at: deadline,
                    signal: Some(S::NAME.to_string()),
                },
            )
            .await;
        }
    }

    /// In a saga: wait for a signal, however long it takes.
    pub async fn wait<S: Signal>(&self) -> S::Value {
        match self.await_signal::<S>(None).await {
            Some(value) => value,
            None => die(&self.rt, "a wait without a deadline ended".to_string()).await,
        }
    }

    /// In a saga: wait for a signal, or `None` once `timeout` has passed on the clock.
    pub async fn wait_for<S: Signal>(&self, timeout: Duration) -> Option<S::Value> {
        let deadline = (self.now() + timeout).0;
        self.await_signal::<S>(Some(deadline)).await
    }
}

impl Inner {
    /// The task being polled. A future of [`Effects`] is only ever polled by the runtime.
    fn running(&self) -> u64 {
        self.tasks
            .iter()
            .find(|task| task.fut.is_none() && task.start.is_none())
            .map(|task| task.id)
            .expect("Effects are used from a policy or a saga the model runs")
    }
}

/// Run a future to its end on this thread, sleeping while it waits.
pub(crate) fn block_on<F: Future>(future: F) -> F::Output {
    use std::sync::Arc;
    use std::task::{Wake, Waker};
    struct Unpark(std::thread::Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(output) => return output,
            Poll::Pending => std::thread::park(),
        }
    }
}

pub(crate) fn erase_adapter<O, F, Fut>(adapter: F) -> Rc<dyn Any>
where
    O: Operation,
    F: Fn(O) -> Fut + 'static,
    Fut: Future<Output = Result<O::Output, O::Error>> + 'static,
{
    let boxed: Adapter<O> = Box::new(move |operation| Box::pin(adapter(operation)));
    Rc::new(boxed)
}
