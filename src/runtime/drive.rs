use crate::time::Timestamp;
use std::cell::RefCell;
use std::future::poll_fn;
use std::task::{Context, Poll};

use super::{
    Access, Body, Death, Ended, Failure, Halted, Inner, Note, Ready, RunStatus, RuntimeFailure,
    Shared, TaskKey, TaskState, Unit,
};
use crate::message::Defect;

/// Picks which ready unit runs next, and learns what each one read and
/// wrote (src/runtime/access.rs: the conflict relation).
pub(crate) trait Scheduler {
    /// Called only when more than one is ready: the index of the one to run.
    fn choose(&mut self, ready: &[Ready]) -> usize;
    /// A unit ran, or ran on after it waited: what it read and wrote this time.
    fn ran(&mut self, unit: &Ready, access: Access);
}

/// Runs the first ready unit, in the order they were queued.
pub(crate) struct InOrder;
impl Scheduler for InOrder {
    fn choose(&mut self, _: &[Ready]) -> usize {
        0
    }
    fn ran(&mut self, _: &Ready, _: Access) {}
}

/// Run one task until it ends, yields its turn, or waits: the unit it ran,
/// and what it read and wrote.
pub(super) fn run_unit(rt: &Shared, id: u64, cx: &mut Context<'_>) -> (Ready, Access) {
    // The task leaves the queue for its poll and goes back to its place
    // after it, unless it ended: its future reaches the runtime as it runs,
    // so the runtime is not borrowed across the poll. Nothing that runs
    // during a poll looks for the task polled (the wakes it can reach wake
    // only parked tasks), and nothing but this removes a task, so its place
    // is still its place.
    let (at, mut task, now) = {
        let mut inner = rt.borrow_mut();
        inner.note = None;
        inner.external = false;
        inner.current = Some(id);
        inner.access = Access::default();
        let at = inner
            .tasks
            .iter()
            .position(|task| task.id == id)
            .expect("drive runs a task it read from the queue, with no poll in between");
        (
            at,
            inner.tasks.remove(at),
            Timestamp::from_millis(inner.now),
        )
    };
    // Its span starts as it first runs, before its future is made in it.
    if let Some(span) = &task.span {
        span.open(now);
    }
    let ran = Ready {
        unit: Unit {
            task: task.key.clone(),
            turn: task.turn,
        },
        label: task.label.clone(),
    };
    let mut fut = match task.body {
        Body::Start(start) => start(rt),
        Body::Started(fut) => fut,
    };
    let poll = fut.as_mut().poll(cx);
    let mut dropped = None;
    let mut released = None;
    let mut died = None;
    let access = {
        let mut inner = rt.borrow_mut();
        inner.current = None;
        let note = inner.note.take();
        let external = std::mem::take(&mut inner.external);
        let goes_on = match (poll, note) {
            (Poll::Ready(()), _) => false,
            (Poll::Pending, Some(Note::Yielded(what))) => {
                task.state = TaskState::Ready;
                task.ticket = inner.next();
                task.turn += 1;
                task.label = if task.turn > 1 {
                    format!("{} → {what} (step {})", task.base, task.turn)
                } else {
                    format!("{} → {what}", task.base)
                };
                true
            }
            (Poll::Pending, Some(Note::Busy)) => {
                task.state = TaskState::Busy;
                true
            }
            (Poll::Pending, Some(Note::Parked { wake_at, signal })) => {
                // A branch still waits on a real call: poll it when that ends.
                task.state = if external {
                    TaskState::External
                } else {
                    TaskState::Parked
                };
                task.wake_at = wake_at;
                task.signal = signal;
                true
            }
            (Poll::Pending, Some(Note::Died(defect))) => {
                inner.died(id, &task.key, &task.base, defect.clone());
                died = Some(Ended::Died(defect));
                false
            }
            (Poll::Pending, Some(Note::Interrupted)) => {
                inner.interrupted(id, &task.key, &task.base);
                died = Some(Ended::Interrupted);
                false
            }
            (Poll::Pending, None) => {
                task.state = TaskState::External;
                true
            }
        };
        if goes_on {
            task.body = Body::Started(fut);
            inner.tasks.insert(at, task);
        } else {
            dropped = Some(fut);
            released = task.span.take().map(|span| {
                let ended = died.unwrap_or_else(|| inner.ended(&task.key));
                (span, ended, Timestamp::from_millis(inner.now))
            });
        }
        std::mem::take(&mut inner.access)
    };
    // Dropped outside the borrow: a future may reach the runtime as it goes.
    drop(dropped);
    // Let go of its span once what it ran ended, its own spans first.
    if let Some((span, ended, now)) = released {
        span.release(now, ended);
    }
    (ran, access)
}

impl Inner {
    /// A task died with a defect: its calls go, and a saga run ends with it;
    /// any other task fails the story.
    fn died(&mut self, id: u64, task: &TaskKey, base: &str, defect: Defect) {
        self.calls.retain(|call| call.how.task != id);
        match task {
            TaskKey::Saga(run) => {
                self.end_run(run, RunStatus::Died(defect.clone()));
                self.deaths.push(Death {
                    run: run.clone(),
                    defect,
                });
            }
            _ => self.failures.push(Failure::Died {
                task: base.to_string(),
                defect,
            }),
        }
    }

    /// A task ended interrupted: its calls go, and a saga run ends
    /// interrupted (which is no death); any other task fails the story, as
    /// upstream's interrupted reaction is one of its failures.
    fn interrupted(&mut self, id: u64, task: &TaskKey, base: &str) {
        self.calls.retain(|call| call.how.task != id);
        match task {
            TaskKey::Saga(run) => self.end_run(run, RunStatus::Interrupted),
            _ => self.failures.push(Failure::Interrupted {
                task: base.to_string(),
            }),
        }
    }
}

/// Run the model until it is idle: every policy, saga and scheduled command
/// that can run has run, and each one left either ended or waits for the
/// story (or the host). What failed on the way is in `failures`: a story
/// fails on it (see [`settle`]), a host keeps it for its embedder to read.
pub(crate) fn drive(
    rt: &Shared,
    scheduler: &RefCell<dyn Scheduler + '_>,
    cx: &mut Context<'_>,
) -> Poll<Result<(), Halted>> {
    for _ in 0..10_000 {
        // A host callback's fault halts the run where it stands.
        if let Some(fault) = &rt.borrow().fault {
            return Poll::Ready(Err(Halted::Faulted(fault.clone())));
        }
        // A task in the middle of its turn finishes it before anything else
        // runs, however long its host takes to get there.
        let busy = rt
            .borrow()
            .tasks
            .iter()
            .find(|task| task.state == TaskState::Busy)
            .map(|task| task.id);
        if let Some(id) = busy {
            let (ran, access) = run_unit(rt, id, cx);
            scheduler.borrow_mut().ran(&ran, access);
            let still = rt
                .borrow()
                .tasks
                .iter()
                .any(|task| task.id == id && task.state == TaskState::Busy);
            if still {
                return Poll::Pending;
            }
            continue;
        }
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
                return Poll::Ready(Ok(()));
            }
            let mut progressed = false;
            for id in waiting {
                let (ran, access) = run_unit(rt, id, cx);
                scheduler.borrow_mut().ran(&ran, access);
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
        let units: Vec<Ready> = ready.iter().map(|(_, ready)| ready.clone()).collect();
        let choice = if ready.len() > 1 {
            scheduler.borrow_mut().choose(&units).min(ready.len() - 1)
        } else {
            0
        };
        let (ran, access) = run_unit(rt, ready[choice].0, cx);
        scheduler.borrow_mut().ran(&ran, access);
    }
    Poll::Ready(Err(Halted::DidNotSettle))
}

/// Run the model until it settles, as a story's step and `Verify` do:
/// until it is idle (see [`drive`]), failing with the first policy or
/// projection that failed on the way or before.
///
/// # Errors
/// A host callback's fault, a failure, or a model that never settles.
pub(crate) async fn settle(
    rt: &Shared,
    scheduler: &RefCell<dyn Scheduler + '_>,
) -> Result<(), RuntimeFailure> {
    poll_fn(|cx| drive(rt, scheduler, cx))
        .await
        .map_err(|halted| match halted {
            Halted::Faulted(fault) => RuntimeFailure::Faulted(fault),
            Halted::DidNotSettle => RuntimeFailure::DidNotSettle,
        })?;
    match rt.borrow().failures.first() {
        Some(failure) => Err(RuntimeFailure::Failed(failure.clone())),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use crate::dynamic::DynEffects;
    use crate::prelude::*;
    use std::cell::RefCell;
    use std::future::poll_fn;
    use std::rc::Rc;
    use std::task::Poll;

    #[derive(Clone, Debug, PartialEq, alchemy_domain_derive::Message)]
    enum SourceEvent {
        Kicked,
    }
    #[derive(Clone, Debug, PartialEq, alchemy_domain_derive::Message)]
    enum RegistryEvent {
        Put(&'static str),
    }

    struct Source;
    impl Aggregate for Source {
        const NAME: &'static str = "Source";
        type State = ();
        type Event = SourceEvent;
        type Commands = Kick;
        fn evolve((): (), _: &SourceEvent, _: &Envelope<'_>) {}
    }
    struct Registry;
    impl Aggregate for Registry {
        const NAME: &'static str = "Registry";
        type State = Vec<&'static str>;
        type Event = RegistryEvent;
        type Commands = Put;
        fn evolve(
            mut state: Vec<&'static str>,
            event: &RegistryEvent,
            _: &Envelope<'_>,
        ) -> Vec<&'static str> {
            let RegistryEvent::Put(who) = event;
            state.push(who);
            state
        }
    }

    #[derive(Clone, Debug, PartialEq, alchemy_domain_derive::Message)]
    struct Kick;
    impl Command for Kick {
        const NAME: &'static str = "Kick";
        type Rejection = Never;
        type Reply = ();
    }
    impl Handles<Kick> for Source {
        fn target(_: &Kick) -> String {
            "s".into()
        }
        fn decide(_state: &(), _: &Kick, _: &Cx<'_>) -> Result<Vec<SourceEvent>, Never> {
            Ok(vec![SourceEvent::Kicked])
        }
        fn reply(_state: &(), _: &Kick) {}
    }
    #[derive(Clone, Debug, PartialEq, alchemy_domain_derive::Message)]
    struct Put(&'static str);
    impl Command for Put {
        const NAME: &'static str = "Put";
        type Rejection = Never;
        type Reply = ();
    }
    impl Handles<Put> for Registry {
        fn target(_: &Put) -> String {
            "r".into()
        }
        fn decide(
            _: &Vec<&'static str>,
            put: &Put,
            _: &Cx<'_>,
        ) -> Result<Vec<RegistryEvent>, Never> {
            Ok(vec![RegistryEvent::Put(put.0)])
        }
        fn reply(_: &Vec<&'static str>, _: &Put) {}
    }

    type Log = Rc<RefCell<Vec<String>>>;

    /// Waits for its host `holds` times, at the start of its turn and after its
    /// command, as a policy written in another language does.
    struct Slow {
        holds: usize,
        log: Log,
    }
    impl Slow {
        async fn host(&self, cx: &Effects) {
            for _ in 0..self.holds {
                poll_fn(|context| {
                    context.waker().wake_by_ref();
                    Poll::Ready(())
                })
                .await;
                DynEffects::hold(cx).await;
            }
        }
    }
    impl Policy for Slow {
        const NAME: &'static str = "Slow";

        fn sources(sources: &mut PolicySources<Self>) {
            sources.from::<Source>();
        }
    }

    impl Reacts<Source> for Slow {
        async fn react(&self, cx: Effects, _: Trigger<Source>) {
            self.log.borrow_mut().push("slow starts".into());
            self.host(&cx).await;
            self.log.borrow_mut().push("slow sends".into());
            let _ = cx.send(Put("slow")).await;
            self.host(&cx).await;
            let seen = cx.state(&Registry::at("r"));
            self.log.borrow_mut().push(format!("slow saw {seen:?}"));
        }
    }
    struct Quick(Log);
    impl Policy for Quick {
        const NAME: &'static str = "Quick";

        fn sources(sources: &mut PolicySources<Self>) {
            sources.from::<Source>();
        }
    }

    impl Reacts<Source> for Quick {
        async fn react(&self, cx: Effects, _: Trigger<Source>) {
            self.0.borrow_mut().push("quick sends".into());
            let _ = cx.send(Put("quick")).await;
        }
    }

    /// The orders a story ran, and what the policies did in each.
    fn run(holds: usize) -> Vec<Vec<String>> {
        let runs: Rc<RefCell<Vec<Vec<String>>>> = Rc::default();
        let model = Model::builder("Hosted")
            .aggregate::<Source>()
            .aggregate::<Registry>()
            .policy_with(move |resources| Slow {
                holds,
                log: resources.shared(),
            })
            .policy_with(|resources| Quick(resources.shared()))
            .build()
            .unwrap();
        let seen = runs.clone();
        Story::new(model)
            .scenario()
            .when(Kick)
            .then(&Source::at("s"), [SourceEvent::Kicked])
            .then(
                &Registry::at("r"),
                [any_order([
                    RegistryEvent::Put("slow"),
                    RegistryEvent::Put("quick"),
                ])],
            )
            .resource::<RefCell<Vec<String>>>(move |log| {
                seen.borrow_mut().push(log.take());
                true
            })
            .check();
        runs.take()
    }

    #[test]
    fn a_task_waiting_on_its_host_keeps_its_turn() {
        let native = run(0);
        assert_eq!(
            native.len(),
            2,
            "both orders of the two writers run: {native:?}"
        );
        // However long the host takes, the turns are the native ones: nothing
        // runs while a task is in the middle of its turn.
        assert_eq!(run(3), native);
    }
}
