//! Saga runs: starting one, where it is and how it ended, its signals,
//! and its sleeps and waits on the story's clock.

use crate::dynamic::{Key, Name, Val};
use crate::runtime::{Note, Resource, RunKey, RunStatus, SignalKey, Starting, start};
use crate::saga::Interrupted;
use std::time::Duration;

use super::{Effects, die, interrupt, pause};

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
        let mut inner = self.rt.state_mut();
        inner.polling.access.read(Resource::Run((**run).clone()));
        if inner.interrupts.contains(&**run) {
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
            run: (*run).clone(),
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
}
