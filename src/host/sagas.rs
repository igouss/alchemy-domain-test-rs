//! Saga runs through a host (upstream's saga client): start one (once per
//! key), read where it is, wait for its result, and signal it.

use crate::definition::NotInModel;
use crate::dynamic::{Key, Name, Val};
use crate::message::Defect;
use crate::runtime::{RunKey, RunStatus, SignalKey, Starting, start};
use crate::saga::{Saga, SagaStatus, Signal, saga_ended, saga_status};
use std::future::poll_fn;
use std::task::Poll;

use super::{Caller, Host, SagaError};

/// A saga run, as starting it names it (upstream's `executionId`): the
/// saga and the key it runs under. Starting it again names the same run.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SagaExecution {
    pub saga: Name,
    pub key: String,
}

impl Host {
    /// Start a run of the saga `S` under a key, unless one runs there
    /// already: whichever start comes first runs, with its input (starting
    /// a saga twice runs it once). It runs as the host settles.
    ///
    /// # Errors
    /// The model runs no saga `S`.
    pub fn start<S: Saga>(&self, key: &str, input: S::Input) -> Result<SagaExecution, NotInModel> {
        self.start_with::<S>(key, input, &Caller::default())
    }

    /// [`start`](Self::start), by a caller: the services its commands are
    /// given, and the span its run links to.
    ///
    /// # Errors
    /// As [`start`](Self::start).
    pub fn start_with<S: Saga>(
        &self,
        key: &str,
        input: S::Input,
        caller: &Caller,
    ) -> Result<SagaExecution, NotInModel> {
        self.start_keyed(S::NAME, &Key::of::<S>(), key, Val::new(input), caller)
    }

    /// Where the run of `S` under a key is.
    ///
    /// # Errors
    /// The model runs no saga `S`.
    pub fn status<S: Saga>(
        &self,
        key: &str,
    ) -> Result<SagaStatus<S::Output, S::Rejection>, NotInModel> {
        let run = self.run_of(S::NAME, &Key::of::<S>(), key)?;
        Ok(saga_status::<S>(self.rt.borrow().sagas.get(&run)))
    }

    /// Wait for the run of `S` under a key to end, started or not yet: its
    /// output. Only running the model ends a run, so it resolves once a
    /// [`settle`](Self::settle) has run it to its end.
    ///
    /// # Errors
    /// Its rejection, its death, its interruption, or the model runs no
    /// saga `S`.
    pub async fn result<S: Saga>(&self, key: &str) -> Result<S::Output, SagaError<S::Rejection>> {
        let ended = self.ended(S::NAME, &Key::of::<S>(), key).await?;
        match saga_ended::<S>(&ended) {
            Ok(Ok(output)) => Ok(output),
            Ok(Err(rejection)) => Err(SagaError::Rejected(rejection)),
            Err(fault) => Err(SagaError::Defect(Defect::new(fault.to_string()))),
        }
    }

    /// Complete the signal `G` the run of `S` under a key waits for, or
    /// will. The run goes on as the host settles.
    ///
    /// # Errors
    /// The model runs no saga `S`.
    pub fn signal<S: Saga, G: Signal>(&self, key: &str, value: G::Value) -> Result<(), NotInModel> {
        self.signal_keyed(
            S::NAME,
            &Key::of::<S>(),
            key,
            &Name::of_static(G::NAME),
            Val::new(value),
        )
    }

    /// Interrupt the run of `S` under a key (upstream's `run.interrupt`):
    /// it stops where it waits, or at its next wait, as the host settles, and
    /// ends [`SagaStatus::Interrupted`]. A run not started, or already
    /// ended, is left as it is.
    ///
    /// # Errors
    /// The model runs no saga `S`.
    pub fn interrupt<S: Saga>(&self, key: &str) -> Result<(), NotInModel> {
        self.interrupt_keyed(S::NAME, &Key::of::<S>(), key)
    }

    /// Interrupt a run of the saga `saga`, as the model knows it by `by`.
    pub(super) fn interrupt_keyed(
        &self,
        saga: &str,
        by: &Key,
        key: &str,
    ) -> Result<(), NotInModel> {
        let run = self.run_of(saga, by, key)?;
        self.rt.borrow_mut().interrupt(&run);
        Ok(())
    }

    /// The run of the saga `saga`, as the model knows it by `by`, under `key`.
    pub(super) fn run_of(&self, saga: &str, by: &Key, key: &str) -> Result<RunKey, NotInModel> {
        let model = self.rt.borrow().model.clone();
        let at = model.saga_of(saga, by)?;
        Ok(RunKey::new(model.sagas[at].name.clone(), key))
    }

    /// Start a run of the saga `saga`, as the model knows it by `by`.
    pub(super) fn start_keyed(
        &self,
        saga: &str,
        by: &Key,
        key: &str,
        input: Val,
        caller: &Caller,
    ) -> Result<SagaExecution, NotInModel> {
        let run = self.run_of(saga, by, key)?;
        let starting = Starting {
            saga: &run.saga,
            key: run.key.clone(),
            input,
            services: &self.services_of(caller),
            // Its own flow, as a run a story starts.
            correlation: None,
            parent: self.parent_of(caller),
        };
        start(&self.rt, starting);
        Ok(SagaExecution {
            saga: run.saga,
            key: run.key,
        })
    }

    /// Complete the signal `signal` of a run of the saga `saga`.
    pub(super) fn signal_keyed(
        &self,
        saga: &str,
        by: &Key,
        key: &str,
        signal: &Name,
        value: Val,
    ) -> Result<(), NotInModel> {
        let run = self.run_of(saga, by, key)?;
        let signal = SignalKey {
            run,
            signal: signal.clone(),
        };
        self.rt.borrow_mut().signal(signal, value);
        Ok(())
    }

    /// Wait for a run of the saga `saga` to end: how it ended.
    pub(super) async fn ended<R>(
        &self,
        saga: &str,
        by: &Key,
        key: &str,
    ) -> Result<Result<Val, Val>, SagaError<R>> {
        let run = self.run_of(saga, by, key).map_err(SagaError::NotInModel)?;
        poll_fn(|cx| match self.rt.borrow().sagas.get(&run) {
            Some(RunStatus::Ended(ended)) => Poll::Ready(Ok(ended.clone())),
            Some(RunStatus::Died(defect)) => Poll::Ready(Err(SagaError::Died(defect.clone()))),
            Some(RunStatus::Interrupted) => Poll::Ready(Err(SagaError::Interrupted)),
            None | Some(RunStatus::Running) => {
                self.waiting.borrow_mut().push(cx.waker().clone());
                Poll::Pending
            }
        })
        .await
    }
}
