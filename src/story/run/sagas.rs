use crate::block::Name;
use crate::dynamic::{Key, Val};
use crate::runtime::{RunKey, SagaEntry, SagaOutcome, SignalKey, Starting, start};
use crate::story::report::Compared;
use crate::story::{SagaCheck, StepFailed};

use super::{Fail, StoryRun};

impl StoryRun<'_, '_> {
    /// Start a run of the saga under `key`: its own flow, linked to the
    /// span the story runs in.
    pub(super) async fn start(
        &mut self,
        saga: &Key,
        key: &str,
        input: &Val,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        self.known(|model| model.saga_of(saga), fail)?;
        let starting = Starting {
            saga: saga.name(),
            key: key.to_string(),
            input: input.clone(),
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
        let signal =
            SignalKey { run: RunKey::new(saga.name().clone(), key), signal: signal.clone() };
        self.rt.state_mut().signal(self.rt, signal, value.clone());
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
        let run = RunKey::new(saga.name().clone(), key);
        let inner = self.rt.state();
        let actual = inner.sagas.get(&run);
        if let Err(Compared { expected, actual }) = check(actual) {
            return Err(fail(format!("{saga}\n  expected {expected}\n  actual   {actual}")));
        }
        if matches!(actual, Some(SagaEntry::Finished(SagaOutcome::Died(_)))) {
            self.asserted_deaths.insert(run);
        }
        Ok(())
    }
}
