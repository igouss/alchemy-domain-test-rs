use crate::Defect;
use crate::dynamic::Fault;
use std::future::poll_fn;
use std::task::{Context, Poll};

use super::{
    AccessSet, ActivePoll, Death, Ended, Failure, Inner, Note, Ready, Run, Runtime, RuntimeFailure,
    SagaOutcome, TaskKey, TaskState, Unit, Unsettled,
};

/// Picks which ready unit runs next, and learns what each one read and
/// wrote (src/runtime/access.rs: the conflict relation).
pub(crate) trait Scheduler {
    /// Called only when more than one is ready: the index of the one to run.
    fn choose(&mut self, ready: &[Ready]) -> usize;
    /// A unit ran, or ran on after it waited: what it read and wrote this time.
    fn ran(&mut self, unit: &Unit, access: AccessSet);
    fn tracks_access(&self) -> bool {
        false
    }
}

/// Runs the first ready unit, in the order they were queued.
pub(crate) struct InOrder;
impl Scheduler for InOrder {
    fn choose(&mut self, _: &[Ready]) -> usize {
        0
    }
    fn ran(&mut self, _: &Unit, _: AccessSet) {}
}

/// What the next iteration of [`drive`] should do, decided under a single
/// borrow of the runtime's state.
enum DriveStep {
    Faulted(Fault),
    RunBusy(u64),
    RunReady(u64),
    PollExternal(Vec<u64>),
    Idle,
}

/// Run the task `id` until it ends, yields its turn, or waits, and tell the
/// scheduler what its unit read and wrote: the state it is left in, unless
/// it ended. It is out of the queue for its poll.
fn run_unit(
    rt: &Runtime,
    id: u64,
    scheduler: &mut dyn Scheduler,
    cx: &mut Context<'_>,
) -> Option<TaskState> {
    struct PollCleanup<'a> {
        rt: &'a Runtime,
        active: bool,
    }
    impl Drop for PollCleanup<'_> {
        fn drop(&mut self) {
            if self.active {
                let _ = self.rt.finish_poll();
            }
        }
    }
    let mut task = {
        let mut inner = rt.state_mut();
        let task = inner.tasks.remove(&id)?;
        let tracks = scheduler.tracks_access() || task.key.redelivered().is_some();
        rt.begin_poll(id, tracks);
        task
    };
    let mut cleanup = PollCleanup { rt, active: true };
    // Its span starts as it first runs, before its future is made in it.
    if let Some(span) = &task.span {
        span.open(rt.now());
    }
    let ran = task.unit();
    let mut fut = match task.start.take() {
        Some(start) => start(rt),
        None => rt.running.borrow_mut().remove(&id)?,
    };
    let poll = fut.as_mut().poll(cx);
    cleanup.active = false;
    let ActivePoll { note, external, access, .. } = rt.finish_poll()?;
    let mut died = None;
    let (left, released) = {
        let mut inner = rt.state_mut();
        let goes_on = match (poll, note) {
            (Poll::Ready(()), _) => false,
            (Poll::Pending, Some(Note::Yielded(what))) => {
                task.state = TaskState::Ready { ticket: inner.next() };
                task.turn += 1;
                task.yielded = Some(what);
                true
            }
            (Poll::Pending, Some(Note::Busy)) => {
                task.state = TaskState::Busy;
                true
            }
            (Poll::Pending, Some(Note::Parked(wait))) => {
                // A branch still waits on a real call: poll it when that ends.
                task.state = if external { TaskState::External } else { TaskState::Parked(wait) };
                true
            }
            (Poll::Pending, Some(Note::Died(defect))) => {
                inner.died(rt, id, &task.key, &task.base, defect.clone());
                died = Some(Ended::Died(defect));
                false
            }
            (Poll::Pending, Some(Note::Interrupted)) => {
                inner.interrupted(rt, id, &task.key, &task.base);
                died = Some(Ended::Interrupted);
                false
            }
            (Poll::Pending, None) => {
                task.state = TaskState::External;
                true
            }
        };
        if goes_on {
            let left = task.state.clone();
            inner.tasks.insert(id, task);
            (Some(left), None)
        } else {
            let released = task.span.take().map(|span| {
                let ended = died.unwrap_or_else(|| inner.ended(&task.key));
                (span, ended, rt.now())
            });
            (None, released)
        }
    };
    if left.is_some() {
        rt.running.borrow_mut().insert(id, fut);
    } else {
        drop(fut);
    }
    // Let go of its span once what it ran ended, its own spans first.
    if let Some((span, ended, now)) = released {
        span.release(now, ended);
    }
    if let Some(access) = access {
        scheduler.ran(&ran, access);
    }
    left
}

impl Inner {
    /// A task died with a defect: its calls go, and a saga run ends with it;
    /// any other task fails the story.
    fn died(&mut self, rt: &Run, id: u64, task: &TaskKey, base: &str, defect: Defect) {
        self.drop_task_waits(id);
        match task {
            TaskKey::Saga(run) => {
                self.end_run(rt, run, SagaOutcome::Died(defect.clone()));
                self.deaths.push(Death { run: run.clone(), defect });
            }
            _ => self.failures.push(Failure::Died { task: base.to_string(), defect }),
        }
    }

    /// A task ended interrupted: its calls go, and a saga run ends
    /// interrupted (which is no death); any other task fails the story, as
    /// upstream's interrupted reaction is one of its failures.
    fn interrupted(&mut self, rt: &Run, id: u64, task: &TaskKey, base: &str) {
        self.drop_task_waits(id);
        match task {
            TaskKey::Saga(run) => self.end_run(rt, run, SagaOutcome::Interrupted),
            _ => self.failures.push(Failure::Interrupted { task: base.to_string() }),
        }
    }
}

fn next_step(rt: &Runtime, scheduler: &mut dyn Scheduler) -> DriveStep {
    if let Some(fault) = rt.faulted() {
        return DriveStep::Faulted(fault);
    }
    let mut inner = rt.state_mut();
    // A task in the middle of its turn finishes it before anything else
    // runs, however long its host takes to get there.
    if let Some(id) = inner.first(|state| matches!(state, TaskState::Busy)) {
        return DriveStep::RunBusy(id);
    }
    inner.fire_due(rt);
    let ready = inner.ready();
    match ready.as_slice() {
        [] => {}
        [(id, _)] => return DriveStep::RunReady(*id),
        _ => {
            let choices: Vec<Ready> = ready.iter().map(|(_, task)| task.ready()).collect();
            let choice = scheduler.choose(&choices);
            return DriveStep::RunReady(ready[choice.min(ready.len() - 1)].0);
        }
    }
    // Real calls take real time: wait for them instead of spinning.
    let waiting: Vec<u64> = (inner.tasks.iter())
        .filter(|(_, task)| matches!(task.state, TaskState::External))
        .map(|(id, _)| *id)
        .collect();
    if waiting.is_empty() { DriveStep::Idle } else { DriveStep::PollExternal(waiting) }
}

/// Run the model until it is idle: every policy, saga and scheduled command
/// that can run has run, and each one left either ended or waits for the
/// story (or the host). What failed on the way is in `failures`: a story
/// fails on it (see [`settle`]), a host keeps it for its embedder to read.
pub(crate) fn drive(
    rt: &Runtime,
    scheduler: &mut dyn Scheduler,
    cx: &mut Context<'_>,
) -> Poll<Result<(), Unsettled>> {
    for _ in 0..10_000 {
        match next_step(rt, scheduler) {
            DriveStep::Faulted(fault) => return Poll::Ready(Err(Unsettled::Faulted(fault))),
            DriveStep::RunBusy(id) => {
                if matches!(run_unit(rt, id, scheduler, cx), Some(TaskState::Busy)) {
                    return Poll::Pending;
                }
            }
            DriveStep::RunReady(id) => {
                run_unit(rt, id, scheduler, cx);
            }
            DriveStep::PollExternal(waiting) => {
                let mut progressed = false;
                for id in waiting {
                    progressed |=
                        !matches!(run_unit(rt, id, scheduler, cx), Some(TaskState::External));
                }
                if !progressed {
                    return Poll::Pending;
                }
            }
            DriveStep::Idle => return Poll::Ready(Ok(())),
        }
    }
    Poll::Ready(Err(Unsettled::DidNotSettle))
}

/// Run the model until it settles, as a story's step and `Verify` do:
/// until it is idle (see [`drive`]), failing with the first policy or
/// projection that failed on the way or before.
///
/// # Errors
/// A host callback's fault, a failure, or a model that never settles.
pub(crate) async fn settle(
    rt: &Runtime,
    scheduler: &mut dyn Scheduler,
) -> Result<(), RuntimeFailure> {
    (poll_fn(|cx| drive(rt, scheduler, cx)).await).map_err(RuntimeFailure::Halted)?;
    first_failure(&rt.state())
}

/// Hand every batch the run holds over, as a story's step ends.
///
/// # Errors
/// A host callback's fault, or a failure.
pub(crate) fn handed_over(rt: &Runtime) -> Result<(), RuntimeFailure> {
    let mut inner = rt.state_mut();
    inner.hand_over(rt);
    if let Some(fault) = rt.faulted() {
        return Err(RuntimeFailure::Halted(Unsettled::Faulted(fault)));
    }
    first_failure(&inner)
}

fn first_failure(inner: &Inner) -> Result<(), RuntimeFailure> {
    match inner.failures.first() {
        Some(failure) => Err(RuntimeFailure::Failed(failure.clone())),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use crate::story::any_order;
    use crate::{
        Aggregate, Block, Cx, Effects, Envelope, Handles, InMemory, Model, Policy, Reacts, Story,
        Trigger,
    };
    use alchemy_domain_derive::story;
    use std::cell::RefCell;
    use std::convert::Infallible;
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

    #[derive(Block)]
    struct Source;
    impl Aggregate for Source {
        type State = ();
        type Event = SourceEvent;
        type Commands = Kick;
        fn evolve((): (), _: &SourceEvent, _: &Envelope<'_>) {}
    }
    #[derive(Block)]
    struct Registry;
    impl Aggregate for Registry {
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

    #[derive(
        Clone, Debug, PartialEq, alchemy_domain_derive::Message, alchemy_domain_derive::Command,
    )]
    struct Kick;
    impl Handles<Kick> for Source {
        fn target(_: &Kick) -> String {
            "s".into()
        }
        fn decide(_state: &(), _: &Kick, _: &Cx<'_>) -> Result<Vec<SourceEvent>, Infallible> {
            Ok(vec![SourceEvent::Kicked])
        }
    }
    #[derive(
        Clone, Debug, PartialEq, alchemy_domain_derive::Message, alchemy_domain_derive::Command,
    )]
    struct Put(&'static str);
    impl Handles<Put> for Registry {
        fn target(_: &Put) -> String {
            "r".into()
        }
        fn decide(
            _: &Vec<&'static str>,
            put: &Put,
            _: &Cx<'_>,
        ) -> Result<Vec<RegistryEvent>, Infallible> {
            Ok(vec![RegistryEvent::Put(put.0)])
        }
    }

    type Log = Rc<RefCell<Vec<String>>>;

    /// Waits for its host `holds` times, at the start of its turn and after its
    /// command, as a policy written in another language does.
    #[derive(Policy)]
    #[policy(sources(Source))]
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
                cx.hold().await;
            }
        }
    }

    impl Reacts<Source> for Slow {
        async fn react(&self, cx: Effects, _: Trigger<Source>) {
            self.log.borrow_mut().push("slow starts".into());
            self.host(&cx).await;
            self.log.borrow_mut().push("slow sends".into());
            let _ = cx.send(Put("slow")).await;
            self.host(&cx).await;
            let seen = cx.state(&Registry::at("r")).await;
            self.log.borrow_mut().push(format!("slow saw {seen:?}"));
        }
    }
    #[derive(Policy)]
    #[policy(sources(Source))]
    struct Quick(Log);

    impl Reacts<Source> for Quick {
        async fn react(&self, cx: Effects, _: Trigger<Source>) {
            self.0.borrow_mut().push("quick sends".into());
            let _ = cx.send(Put("quick")).await;
        }
    }

    /// The orders a story ran, and what the policies did in each.
    #[story]
    fn run(holds: usize) -> Vec<Vec<String>> {
        let runs: Rc<RefCell<Vec<Vec<String>>>> = Rc::default();
        let model = Model::builder("Hosted")
            .aggregate(Source)
            .aggregate(Registry)
            .policy(move |resources| Slow { holds, log: resources.shared() })
            .policy(|resources| Quick(resources.shared()))
            .build()
            .unwrap();
        let seen = runs.clone();
        Story::new()
            .when(Kick)
            .then(Source::at("s"), [SourceEvent::Kicked])
            .then(
                Registry::at("r"),
                [any_order([RegistryEvent::Put("slow"), RegistryEvent::Put("quick")])],
            )
            .resource::<RefCell<Vec<String>>>(move |log| {
                seen.borrow_mut().push(log.take());
                true
            })
            .check_on(&InMemory::new(model));
        runs.take()
    }

    #[test]
    fn a_task_waiting_on_its_host_keeps_its_turn() {
        let native = run(0);
        assert_eq!(native.len(), 2, "both orders of the two writers run: {native:?}");
        // However long the host takes, the turns are the native ones: nothing
        // runs while a task is in the middle of its turn.
        assert_eq!(run(3), native);
    }
}
