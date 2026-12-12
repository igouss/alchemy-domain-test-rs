//! The steps about sagas: `start`, `signal` and `saga`.

use crate::dynamic::{Key, Name, Val};
use crate::model::Services;
use crate::runtime::{RunKey, RunStatus, SignalKey, Starting, start};
use crate::story::{SagaCheck, StepFailed};

use super::{Fail, StoryRun};

impl StoryRun<'_, '_> {
    /// Start a run of the saga under `key`, given `carried`, or what was
    /// provided so far: its own flow, linked to the span the story runs in.
    pub(super) async fn start(
        &mut self,
        saga: &Key,
        key: &str,
        input: &Val,
        carried: Option<&Services>,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        self.known(|model| model.saga_of(saga), fail)?;
        let starting = Starting {
            saga: &saga.name,
            key: key.to_string(),
            input: input.clone(),
            services: carried.unwrap_or(&self.provided),
            correlation: None,
            parent: self.rt.setup.telemetry.story_span().cloned(),
        };
        start(self.rt, starting);
        self.settle().await
    }

    pub(super) async fn signal(
        &mut self,
        saga: &Key,
        key: &str,
        signal: &Name,
        value: &Val,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        self.known(|model| model.saga_of(saga), fail)?;
        let signal = SignalKey { run: RunKey::new(saga.name.clone(), key), signal: signal.clone() };
        self.rt.state_mut().signal(signal, value.clone());
        self.settle().await
    }

    pub(super) fn saga(
        &mut self,
        saga: &Key,
        key: &str,
        check: &SagaCheck,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        self.known(|model| model.saga_of(saga), fail)?;
        let run = RunKey::new(saga.name.clone(), key);
        let inner = self.rt.state();
        let actual = inner.sagas.get(&run);
        if let Err((expected, actual)) = check(actual) {
            return Err(fail(format!("{saga}\n  expected {expected}\n  actual   {actual}")));
        }
        if matches!(actual, Some(RunStatus::Died(_))) {
            self.asserted_deaths.insert(run);
        }
        Ok(())
    }
}
