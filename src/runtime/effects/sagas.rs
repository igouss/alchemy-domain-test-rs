use crate::Defect;
use crate::block::Name;
use crate::dynamic::{SagaRun, Val};
use crate::runtime::{
    Inner, LocalFut, Note, Resource, RunKey, SagaEntry, SagaOutcome, SignalKey, Starting, Wait,
    start,
};
use crate::saga::Interrupted;
use std::cell::RefCell;
use std::collections::btree_map::Entry;
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::task::Poll;
use std::time::Duration;

use super::{EffectsOwner, die, interrupt, pause};
use crate::Effects;

enum RunPhase {
    Running { compensations: Vec<Compensation> },
    Compensating { remaining: Vec<Compensation> },
}

/// The saga run effects act in: which run, and the compensations of the
/// steps it has done, in the order they were registered.
pub(crate) struct ActiveRun {
    pub(crate) key: RunKey,
    phase: RefCell<RunPhase>,
}

/// Undoes a step of a saga run, with the run's effects.
type Compensation = Box<dyn FnOnce(Effects) -> LocalFut>;

impl ActiveRun {
    pub(crate) fn new(key: RunKey) -> ActiveRun {
        ActiveRun { key, phase: RefCell::new(RunPhase::Running { compensations: Vec::new() }) }
    }

    fn is_compensating(&self) -> bool {
        matches!(*self.phase.borrow(), RunPhase::Compensating { .. })
    }

    fn has_compensations(&self) -> bool {
        match &*self.phase.borrow() {
            RunPhase::Running { compensations } => !compensations.is_empty(),
            RunPhase::Compensating { remaining } => !remaining.is_empty(),
        }
    }

    fn register(&self, undo: Compensation) {
        match &mut *self.phase.borrow_mut() {
            RunPhase::Running { compensations } => compensations.push(undo),
            RunPhase::Compensating { remaining } => remaining.push(undo),
        }
    }

    fn begin_compensating(&self) -> bool {
        let mut phase = self.phase.borrow_mut();
        match &mut *phase {
            RunPhase::Running { compensations } => {
                if compensations.is_empty() {
                    return false;
                }
                let remaining = std::mem::take(compensations);
                *phase = RunPhase::Compensating { remaining };
                true
            }
            RunPhase::Compensating { remaining } => !remaining.is_empty(),
        }
    }

    fn next_compensation(&self) -> Option<Compensation> {
        match &mut *self.phase.borrow_mut() {
            RunPhase::Compensating { remaining } => remaining.pop(),
            RunPhase::Running { .. } => None,
        }
    }

    /// Run its body, acting through `cx`, to its end, then end the run:
    /// with its output or rejection, its death or its interruption, after
    /// its compensations when it does not complete. Every compensation runs
    /// (one registered while they run too), as upstream closes a scope with
    /// every finalizer: the body's defect ends the run, else the first a
    /// compensation dies with, else an interruption, else the body's end.
    pub(crate) async fn conclude(&self, cx: &Effects, body: SagaRun) {
        let end = cut_short(cx, body, || self.has_compensations()).await;
        let mut undone = Ok(());
        let mut first_panic = None;
        if self.has_compensations()
            && (!matches!(end, Ok(Ok(_))) || cx.interruption().is_err())
            && self.begin_compensating()
        {
            while let Some(undo) = self.next_compensation() {
                match crate::verify::unwinding(cut_short(cx, undo(cx.clone()), || true)).await {
                    Ok(Err(Cut::Died(defect))) => {
                        if matches!(undone, Ok(()) | Err(Cut::Interrupted)) {
                            undone = Err(Cut::Died(defect));
                        }
                    }
                    Ok(Err(Cut::Interrupted)) => {
                        if matches!(undone, Ok(())) {
                            undone = Err(Cut::Interrupted);
                        }
                    }
                    Ok(Ok(())) => {}
                    Err(payload) => {
                        if first_panic.is_none() {
                            first_panic = Some(payload);
                        }
                    }
                }
            }
        }
        if let Some(payload) = first_panic {
            std::panic::resume_unwind(payload);
        }
        match (end, undone) {
            (Err(Cut::Died(defect)), _) | (_, Err(Cut::Died(defect))) => die(&cx.rt, defect).await,
            (Err(Cut::Interrupted), _) | (_, Err(Cut::Interrupted)) => interrupt(&cx.rt).await,
            (Ok(ended), Ok(())) => {
                (cx.rt.state_mut()).end_run(&cx.rt, &self.key, SagaOutcome::Ended(ended));
            }
        }
    }
}

/// How a saga run's body or one of its compensations was cut short.
enum Cut {
    Died(Defect),
    Interrupted,
}

/// Poll `fut` until it ends. While `intercepts`, a death or an
/// interruption ends it there instead of ending the task, and what it waited
/// on goes with it, as when the runtime ends a task.
async fn cut_short<F: Future + Unpin>(
    cx: &Effects,
    mut fut: F,
    intercepts: impl Fn() -> bool,
) -> Result<F::Output, Cut> {
    poll_fn(move |context| {
        if let Poll::Ready(ended) = Pin::new(&mut fut).poll(context) {
            return Poll::Ready(Ok(ended));
        }
        if !intercepts() {
            return Poll::Pending;
        }
        let Some((task, note)) = cx.rt.take_cut_note() else {
            return Poll::Pending;
        };
        let cut = match note {
            Note::Died(defect) => Cut::Died(defect),
            Note::Interrupted => Cut::Interrupted,
            _ => return Poll::Pending,
        };
        cx.rt.state_mut().drop_task_waits(task);
        Poll::Ready(Err(cut))
    })
    .await
}

impl Effects {
    /// Start a run of the model's saga named `saga` (which it has) under a
    /// key, unless one runs there already: whichever start comes first runs,
    /// with its input. The run belongs to this task's flow, and links to its span.
    pub(crate) fn launch_at(&self, saga: &str, key: String, input: Val) {
        start(
            &self.rt,
            Starting {
                saga,
                key,
                input,
                correlation: self.within.correlation.clone(),
                parent: self.parent().cloned(),
            },
        );
    }

    /// Read the saga entry for `run`, recording the read access first.
    pub(crate) fn read_run<T>(
        &self,
        run: &RunKey,
        read: impl FnOnce(Option<&SagaEntry>) -> T,
    ) -> T {
        self.rt.read_access(Resource::Run(run.clone()));
        read(self.rt.state().sagas.get(run))
    }

    pub(crate) fn signal_run(&self, signal: SignalKey, value: Val) {
        self.rt.state_mut().signal(&self.rt, signal, value);
    }

    pub(crate) fn interrupt_run(&self, run: &RunKey) {
        self.rt.state_mut().interrupt(&self.rt, run);
    }

    pub(super) fn check_interrupted(&self, inner: &Inner) -> Result<(), Interrupted> {
        let EffectsOwner::Saga { run, .. } = &self.owner else {
            return Ok(());
        };
        if run.is_compensating() {
            return Ok(());
        }
        self.rt.read_access(Resource::Run(run.key.clone()));
        if matches!(inner.sagas.get(&run.key), Some(SagaEntry::Running { interrupted: true, .. })) {
            Err(Interrupted)
        } else {
            Ok(())
        }
    }

    /// Whether the saga run these effects belong to goes on: `Interrupted`
    /// once it is interrupted (having read so).
    pub(crate) fn interruption(&self) -> Result<(), Interrupted> {
        let EffectsOwner::Saga { run, .. } = &self.owner else {
            return Ok(());
        };
        if run.is_compensating() {
            return Ok(());
        }
        self.check_interrupted(&self.rt.state())
    }

    /// What a wait answered, for a typed saga: its value, or the task ends
    /// interrupted there.
    pub(crate) async fn uninterrupted<T>(&self, waited: Result<T, Interrupted>) -> T {
        match waited {
            Ok(value) => value,
            Err(Interrupted) => interrupt(&self.rt).await,
        }
    }

    /// Wait for the run of `saga` under `key` to end, started or not yet: its
    /// output, or its rejection. A run that dies ends the waiting task with
    /// the run's defect, as upstream's `Run.result` dies with it.
    ///
    /// # Errors
    /// `Interrupted`: the run waited for was interrupted (upstream's
    /// `Run.result` is interrupted with it), or this task's own run is.
    pub(crate) async fn run_ended(&self, run: &RunKey) -> Result<Result<Val, Val>, Interrupted> {
        enum WaitStep {
            Died(Defect),
            Ended(Result<Val, Val>),
            Interrupted,
            Park,
        }
        let rt = &self.rt;
        loop {
            let step = {
                rt.read_access(Resource::Run(run.clone()));
                let mut inner = rt.state_mut();
                match inner.sagas.get(run) {
                    Some(SagaEntry::Finished(SagaOutcome::Died(defect))) => {
                        WaitStep::Died(defect.clone())
                    }
                    Some(SagaEntry::Finished(SagaOutcome::Ended(ended))) => {
                        WaitStep::Ended(ended.clone())
                    }
                    Some(SagaEntry::Finished(SagaOutcome::Interrupted)) => WaitStep::Interrupted,
                    None | Some(SagaEntry::Unstarted { .. } | SagaEntry::Running { .. }) => {
                        if self.check_interrupted(&inner).is_err() {
                            WaitStep::Interrupted
                        } else {
                            let task = rt.running_task();
                            match inner.sagas.entry(run.clone()) {
                                Entry::Occupied(mut occupied) => match occupied.get_mut() {
                                    SagaEntry::Unstarted { waiters }
                                    | SagaEntry::Running { waiters, .. } => {
                                        if !waiters.contains(&task) {
                                            waiters.push(task);
                                        }
                                    }
                                    SagaEntry::Finished(_) => {}
                                },
                                Entry::Vacant(vacant) => {
                                    vacant.insert(SagaEntry::Unstarted { waiters: vec![task] });
                                }
                            }
                            WaitStep::Park
                        }
                    }
                }
            };
            match step {
                WaitStep::Died(defect) => return die(rt, defect).await,
                WaitStep::Ended(ended) => return Ok(ended),
                WaitStep::Interrupted => return Err(Interrupted),
                WaitStep::Park => pause(rt, Note::Parked(Wait::default())).await,
            }
        }
    }

    /// Wait until this much time has passed on the clock. In a saga run that
    /// is interrupted, the run ends there.
    pub async fn sleep(&self, duration: Duration) {
        let slept = self.sleep_for(duration).await;
        self.uninterrupted(slept).await;
    }

    /// Wait until this much time has passed on the clock.
    ///
    /// # Errors
    /// `Interrupted`: the saga run it waits in is interrupted first.
    pub(crate) async fn sleep_for(&self, duration: Duration) -> Result<(), Interrupted> {
        let deadline = self.rt.now().saturating_add(duration);
        while self.rt.now() < deadline {
            self.interruption()?;
            pause(&self.rt, Note::Parked(Wait { wake_at: Some(deadline), signal: None })).await;
        }
        Ok(())
    }

    /// In a saga run: wait for the signal `signal`, for `timeout` on the
    /// clock if given: its value, or `None` once that has passed.
    ///
    /// # Errors
    /// `Interrupted`: the run is interrupted first.
    pub(crate) async fn await_signal(
        &self,
        signal: &Name,
        timeout: Option<Duration>,
    ) -> Result<Option<Val>, Interrupted> {
        let deadline = timeout.map(|timeout| self.rt.now().saturating_add(timeout));
        let EffectsOwner::Saga { run, .. } = &self.owner else {
            return die(&self.rt, format!("{signal} is waited for outside a saga run")).await;
        };
        let key = SignalKey { run: run.key.clone(), signal: signal.clone() };
        loop {
            let step = {
                self.rt.read_access(Resource::Signal(key.clone()));
                let inner = self.rt.state();
                if let Some(value) = inner.signals.get(&key) {
                    Ok(Some(Some(value.clone())))
                } else if deadline.is_some_and(|at| self.rt.now() >= at) {
                    Ok(Some(None))
                } else {
                    self.check_interrupted(&inner).map(|()| None)
                }
            };
            match step? {
                Some(outcome) => return Ok(outcome),
                None => {
                    pause(
                        &self.rt,
                        Note::Parked(Wait { wake_at: deadline, signal: Some(signal.clone()) }),
                    )
                    .await;
                }
            }
        }
    }

    /// In a saga run: undo a step it has done, should the run not complete
    /// (upstream's `withCompensation`). Register it once the step is done.
    /// When the run is rejected, dies or is interrupted, its compensations
    /// run last-first, each handed the run's effects, and then the run ends
    /// as it would have: no wait of theirs is interrupted, every one runs,
    /// and one that dies ends the run died with its defect, unless the run
    /// died of its own. A run that completes runs none.
    /// Outside a saga run, the task ends with a defect.
    pub async fn compensate<F, Fut>(&self, undo: F)
    where
        F: FnOnce(Effects) -> Fut + 'static,
        Fut: Future<Output = ()> + 'static,
    {
        let EffectsOwner::Saga { run, .. } = &self.owner else {
            return die(&self.rt, "a compensation is registered outside a saga run").await;
        };
        let undo: Compensation = Box::new(move |cx| Box::pin(undo(cx)));
        run.register(undo);
    }
}
