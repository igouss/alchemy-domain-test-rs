//! Saga runs through a host (upstream's saga client): start one (once per
//! key), read where it is, wait for its result, and signal it.

use crate::block::Name;
use crate::definition::NotInModel;
use crate::dynamic::{Key, Val};
use crate::message::Defect;
use crate::runtime::{RunKey, RunStatus, SignalKey, Starting, start};
use crate::saga::{Saga, SagaStatus, Signal, saga_ended, saga_status};
use crate::telemetry::SpanContext;
use std::future::poll_fn;
use std::task::Poll;

use super::{Host, SagaError};

/// A saga run, as starting it names it (upstream's `executionId`): the
/// saga and the key it runs under. Starting it again names the same run.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SagaExecution {
    /// The saga the run is of, by its name.
    pub saga: Name,
    /// The key the run was started under: one run per saga and key.
    pub key: String,
}

impl Host {
    /// Start a run of the saga `S` under a key, unless one runs there
    /// already: whichever start comes first runs, with its input (starting
    /// a saga twice runs it once). It runs as the host settles, given none
    /// of the host's services (see [`Executes`](crate::saga::Executes)).
    ///
    /// # Errors
    /// The model runs no saga `S`.
    pub fn start<S: Saga>(
        &self,
        _: S,
        key: &str,
        input: S::Input,
    ) -> Result<SagaExecution, NotInModel> {
        self.start_keyed(&Key::of::<S>(S::NAME), key, Val::new(input), None)
    }

    /// [`start`](Self::start), from `span`, which the run links to.
    ///
    /// # Errors
    /// As [`start`](Self::start).
    pub fn start_within<S: Saga>(
        &self,
        _: S,
        key: &str,
        input: S::Input,
        span: &SpanContext,
    ) -> Result<SagaExecution, NotInModel> {
        self.start_keyed(&Key::of::<S>(S::NAME), key, Val::new(input), Some(span))
    }

    /// Where the run of `S` under a key is.
    ///
    /// # Errors
    /// The model runs no saga `S`.
    pub fn status<S: Saga>(
        &self,
        _: S,
        key: &str,
    ) -> Result<SagaStatus<S::Output, S::Rejection>, NotInModel> {
        let run = self.run_of(&Key::of::<S>(S::NAME), key)?;
        Ok(saga_status::<S>(self.rt.state().sagas.get(&run)))
    }

    /// Wait for the run of `S` under a key to end, started or not yet: its
    /// output. Only running the model ends a run, so it resolves once a
    /// [`settle`](Self::settle) has run it to its end.
    ///
    /// # Errors
    /// Its rejection, its death, its interruption, or the model runs no
    /// saga `S`.
    pub async fn result<S: Saga>(
        &self,
        _: S,
        key: &str,
    ) -> Result<S::Output, SagaError<S::Rejection>> {
        let ended = self.ended(&Key::of::<S>(S::NAME), key).await?;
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
    pub fn signal<S: Saga, G: Signal>(
        &self,
        _: S,
        key: &str,
        _: G,
        value: impl Into<G::Value>,
    ) -> Result<(), NotInModel> {
        let value = Val::new(value.into());
        self.signal_keyed(&Key::of::<S>(S::NAME), key, &Name::of_static(G::NAME), value)
    }

    /// Interrupt the run of `S` under a key (upstream's `run.interrupt`):
    /// it stops where it waits, or at its next wait, as the host settles, and
    /// ends [`SagaStatus::Interrupted`]. A run not started, or already
    /// ended, is left as it is.
    ///
    /// # Errors
    /// The model runs no saga `S`.
    pub fn interrupt<S: Saga>(&self, _: S, key: &str) -> Result<(), NotInModel> {
        self.interrupt_keyed(&Key::of::<S>(S::NAME), key)
    }

    pub(super) fn interrupt_keyed(&self, saga: &Key, key: &str) -> Result<(), NotInModel> {
        let run = self.run_of(saga, key)?;
        self.rt.state_mut().interrupt(&run);
        Ok(())
    }

    pub(super) fn run_of(&self, saga: &Key, key: &str) -> Result<RunKey, NotInModel> {
        let model = self.model();
        let at = model.saga_of(saga)?;
        Ok(RunKey::new(model.sagas[at].name.clone(), key))
    }

    pub(super) fn start_keyed(
        &self,
        saga: &Key,
        key: &str,
        input: Val,
        span: Option<&SpanContext>,
    ) -> Result<SagaExecution, NotInModel> {
        let run = self.run_of(saga, key)?;
        let starting = Starting {
            saga: &run.saga,
            key: run.key.clone(),
            input,
            // Its own flow, as a run a story starts.
            correlation: None,
            parent: self.parent_of(span),
        };
        start(&self.rt, starting);
        Ok(SagaExecution { saga: run.saga, key: run.key })
    }

    /// Complete the signal `signal` of a run of the saga `saga`.
    pub(super) fn signal_keyed(
        &self,
        saga: &Key,
        key: &str,
        signal: &Name,
        value: Val,
    ) -> Result<(), NotInModel> {
        let run = self.run_of(saga, key)?;
        let signal = SignalKey { run, signal: signal.clone() };
        self.rt.state_mut().signal(signal, value);
        Ok(())
    }

    /// Wait for a run of the saga `saga` to end: how it ended.
    pub(super) async fn ended<R>(
        &self,
        saga: &Key,
        key: &str,
    ) -> Result<Result<Val, Val>, SagaError<R>> {
        let run = self.run_of(saga, key).map_err(SagaError::NotInModel)?;
        poll_fn(|cx| match self.rt.state().sagas.get(&run) {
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
