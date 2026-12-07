//! Saga runs: starting one, where it is and how it ended, its signals,
//! its sleeps and waits on the story's clock, and its compensations.

use crate::dynamic::{Key, Name, SagaRun, Val};
use crate::message::Defect;
use crate::runtime::{LocalFut, Note, Resource, RunKey, RunStatus, SignalKey, Starting, start};
use crate::saga::Interrupted;
use std::cell::{Cell, RefCell};
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::task::Poll;
use std::time::Duration;

use super::{Effects, die, interrupt, pause};

/// The saga run effects act in: which run, and the compensations of the
/// steps it has done, in the order they were registered.
pub(crate) struct ActiveRun {
    pub(crate) key: RunKey,
    compensations: RefCell<Vec<Compensation>>,
    /// Its compensations are running: no wait of theirs is interrupted.
    compensating: Cell<bool>,
}

/// Undoes a step of a saga run, with the run's effects.
type Compensation = Box<dyn FnOnce(Effects) -> LocalFut>;

impl ActiveRun {
    pub(crate) fn new(key: RunKey) -> ActiveRun {
        ActiveRun {
            key,
            compensations: RefCell::new(Vec::new()),
            compensating: Cell::new(false),
        }
    }

    /// Run its body, acting through `cx`, to its end, then end the run:
    /// with its output or rejection, its death or its interruption, after
    /// its compensations when it does not complete. Every compensation runs
    /// (one registered while they run too), as upstream closes a scope with
    /// every finalizer: the body's defect ends the run, else the first a
    /// compensation dies with, else an interruption, else the body's end.
    pub(crate) async fn conclude(&self, cx: &Effects, body: SagaRun) {
        let end = cut_short(cx, body, || !self.compensations.borrow().is_empty()).await;
        let mut undone = Ok(());
        if !self.compensations.borrow().is_empty()
            && (!matches!(end, Ok(Ok(_))) || cx.interruption().is_err())
        {
            self.compensating.set(true);
            loop {
                let next = self.compensations.borrow_mut().pop();
                let Some(undo) = next else { break };
                match (cut_short(cx, undo(cx.clone()), || true).await, &undone) {
                    (Err(Cut::Died(defect)), Ok(()) | Err(Cut::Interrupted)) => {
                        undone = Err(Cut::Died(defect));
                    }
                    (Err(Cut::Interrupted), Ok(())) => undone = Err(Cut::Interrupted),
                    _ => {}
                }
            }
        }
        match (end, undone) {
            (Err(Cut::Died(defect)), _) | (_, Err(Cut::Died(defect))) => die(&cx.rt, defect).await,
            (Err(Cut::Interrupted), _) | (_, Err(Cut::Interrupted)) => interrupt(&cx.rt).await,
            (Ok(ended), Ok(())) => {
                (cx.rt.state_mut()).end_run(&self.key, RunStatus::Ended(ended));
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
        let mut inner = cx.rt.state_mut();
        let cut = match inner.polling.note.take() {
            Some(Note::Died(defect)) => Cut::Died(defect),
            Some(Note::Interrupted) => Cut::Interrupted,
            note => {
                inner.polling.note = note;
                return Poll::Pending;
            }
        };
        let task = inner.running();
        inner.calls.retain(|call| call.how.task != task);
        inner.run_waiters.retain(|(_, waiting)| *waiting != task);
        inner.polling.external = false;
        Poll::Ready(Err(cut))
    })
    .await
}

impl Effects {
    /// End the task with a defect unless the model has the saga `key`.
    pub(crate) async fn known_saga(&self, key: &Key) {
        let unknown = self.model().saga_of(key).err();
        if let Some(why) = unknown {
            die::<()>(&self.rt, why.to_string()).await;
        }
    }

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
                services: &self.services,
                correlation: self.within.correlation.clone(),
                parent: self.parent().cloned(),
            },
        );
    }

    /// Where the run of the saga `saga` under `key` is, having read it.
    pub(crate) fn run_status(&self, run: &RunKey) -> Option<RunStatus> {
        let mut inner = self.rt.state_mut();
        inner.polling.access.read(Resource::Run(run.clone()));
        inner.sagas.get(run).cloned()
    }

    /// Complete a signal of a saga run.
    pub(crate) fn signal_run(&self, signal: SignalKey, value: Val) {
        self.rt.state_mut().signal(signal, value);
    }

    /// Interrupt a saga run: see [`Run::interrupt`](crate::saga::Run::interrupt).
    pub(crate) fn interrupt_run(&self, run: &RunKey) {
        self.rt.state_mut().interrupt(run);
    }

    /// Whether the saga run these effects belong to goes on: `Interrupted`
    /// once it is interrupted (having read so).
    ///
    /// # Errors
    /// The run is interrupted.
    pub(crate) fn interruption(&self) -> Result<(), Interrupted> {
        let Some(run) = &self.run else {
            return Ok(());
        };
        if run.compensating.get() {
            return Ok(());
        }
        let mut inner = self.rt.state_mut();
        inner.polling.access.read(Resource::Run(run.key.clone()));
        if inner.interrupts.contains(&run.key) {
            Err(Interrupted)
        } else {
            Ok(())
        }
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
        let rt = &self.rt;
        loop {
            match self.run_status(run) {
                Some(RunStatus::Died(defect)) => return die(rt, defect).await,
                Some(RunStatus::Ended(ended)) => return Ok(ended),
                Some(RunStatus::Interrupted) => return Err(Interrupted),
                None | Some(RunStatus::Running) => {}
            }
            self.interruption()?;
            {
                let mut inner = rt.state_mut();
                let task = inner.running();
                if !inner
                    .run_waiters
                    .iter()
                    .any(|(waited, waiting)| waited == run && *waiting == task)
                {
                    inner.run_waiters.push((run.clone(), task));
                }
            }
            pause(
                rt,
                Note::Parked {
                    wake_at: None,
                    signal: None,
                },
            )
            .await;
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
    pub async fn sleep_for(&self, duration: Duration) -> Result<(), Interrupted> {
        let deadline = self.rt.now().saturating_add(duration);
        while self.rt.now() < deadline {
            self.interruption()?;
            pause(
                &self.rt,
                Note::Parked {
                    wake_at: Some(deadline),
                    signal: None,
                },
            )
            .await;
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
        let Some(run) = self.run.clone() else {
            return die(
                &self.rt,
                format!("{signal} is waited for outside a saga run"),
            )
            .await;
        };
        let key = SignalKey {
            run: run.key.clone(),
            signal: signal.clone(),
        };
        loop {
            let found = {
                let mut inner = self.rt.state_mut();
                inner.polling.access.read(Resource::Signal(key.clone()));
                inner.signals.get(&key).cloned()
            };
            if found.is_some() {
                return Ok(found);
            }
            if deadline.is_some_and(|at| self.rt.now() >= at) {
                return Ok(None);
            }
            self.interruption()?;
            pause(
                &self.rt,
                Note::Parked {
                    wake_at: deadline,
                    signal: Some(signal.clone()),
                },
            )
            .await;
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
        let Some(run) = &self.run else {
            return die(&self.rt, "a compensation is registered outside a saga run").await;
        };
        let undo: Compensation = Box::new(move |cx| Box::pin(undo(cx)));
        run.compensations.borrow_mut().push(undo);
    }
}
