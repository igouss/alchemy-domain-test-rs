//! Saga runs through a host (upstream's saga client).

use crate::Defect;
use crate::block::Name;
use crate::dynamic::{Key, Val};
use crate::runtime::{RunKey, SagaEntry, SagaOutcome, SignalKey, Starting, start};
use crate::saga::{Saga, SagaStatus, Signal, saga_ended, saga_status};
use crate::telemetry::SpanContext;
use std::future::poll_fn;
use std::task::Poll;

use super::{Host, HostError};

/// A saga run, as starting it names it (upstream's `executionId`): the
/// saga and the key it runs under. Starting it again names the same run.
/// See [the module's example](crate::host#examples).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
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
    ) -> Result<SagaExecution, HostError> {
        self.start_keyed(&Key::of::<S>(), key, Val::new(input), None)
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
    ) -> Result<SagaExecution, HostError> {
        self.start_keyed(&Key::of::<S>(), key, Val::new(input), Some(span))
    }

    /// Where the run of `S` under a key is.
    ///
    /// # Errors
    /// The model runs no saga `S`.
    pub fn status<S: Saga>(
        &self,
        _: S,
        key: &str,
    ) -> Result<SagaStatus<S::Output, S::Rejection>, HostError> {
        let run = self.run_of(&Key::of::<S>(), key)?;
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
    ) -> Result<S::Output, HostError<S::Rejection>> {
        let ended = self.ended(&Key::of::<S>(), key).await?;
        match saga_ended::<S>(&ended) {
            Ok(Ok(output)) => Ok(output),
            Ok(Err(rejection)) => Err(HostError::Rejected(rejection)),
            Err(fault) => Err(HostError::Defect(Defect::new(fault.to_string()))),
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
    ) -> Result<(), HostError> {
        let value = Val::new(value.into());
        self.signal_keyed(&Key::of::<S>(), key, &Name::of_static(G::NAME), value)
    }

    /// Interrupt the run of `S` under a key (upstream's `run.interrupt`):
    /// it stops where it waits, or at its next wait, as the host settles, and
    /// ends [`SagaStatus::Interrupted`]. A run not started, or already
    /// ended, is left as it is.
    ///
    /// # Errors
    /// The model runs no saga `S`.
    pub fn interrupt<S: Saga>(&self, _: S, key: &str) -> Result<(), HostError> {
        self.interrupt_keyed(&Key::of::<S>(), key)
    }

    pub(super) fn interrupt_keyed(&self, saga: &Key, key: &str) -> Result<(), HostError> {
        let run = self.run_of(saga, key)?;
        self.rt.state_mut().interrupt(&self.rt, &run);
        Ok(())
    }

    pub(super) fn run_of<R>(&self, saga: &Key, key: &str) -> Result<RunKey, HostError<R>> {
        let model = self.model();
        let at = model.saga_of(saga).map_err(HostError::NotInModel)?;
        Ok(RunKey::new(model.sagas[at].name.clone(), key))
    }

    pub(super) fn start_keyed(
        &self,
        saga: &Key,
        key: &str,
        input: Val,
        span: Option<&SpanContext>,
    ) -> Result<SagaExecution, HostError> {
        let run = self.run_of(saga, key)?;
        let starting = Starting {
            saga: &run.saga,
            key: run.key.to_string(),
            input,
            // Its own flow, as a run a story starts.
            correlation: None,
            parent: self.parent_of(span),
        };
        start(&self.rt, starting);
        Ok(SagaExecution { saga: run.saga, key: run.key.to_string() })
    }

    pub(super) fn signal_keyed(
        &self,
        saga: &Key,
        key: &str,
        signal: &Name,
        value: Val,
    ) -> Result<(), HostError> {
        let run = self.run_of(saga, key)?;
        let signal = SignalKey { run, signal: signal.clone() };
        self.rt.state_mut().signal(&self.rt, signal, value);
        Ok(())
    }

    pub(super) async fn ended<R>(
        &self,
        saga: &Key,
        key: &str,
    ) -> Result<Result<Val, Val>, HostError<R>> {
        let run = self.run_of(saga, key)?;
        poll_fn(|cx| match self.rt.state().sagas.get(&run) {
            Some(SagaEntry::Finished(SagaOutcome::Ended(ended))) => Poll::Ready(Ok(ended.clone())),
            Some(SagaEntry::Finished(SagaOutcome::Died(defect))) => {
                Poll::Ready(Err(HostError::Died(defect.clone())))
            }
            Some(SagaEntry::Finished(SagaOutcome::Interrupted)) => {
                Poll::Ready(Err(HostError::Interrupted))
            }
            None | Some(SagaEntry::Unstarted { .. } | SagaEntry::Running { .. }) => {
                let mut waiting = self.waiting.borrow_mut();
                if !waiting.iter().any(|waker| waker.will_wake(cx.waker())) {
                    waiting.push(cx.waker().clone());
                }
                Poll::Pending
            }
        })
        .await
    }
}
