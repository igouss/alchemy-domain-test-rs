//! The steps about sagas: `start`, `signal` and `saga`.

use crate::dynamic::{Name, Val};
use crate::runtime::{RunKey, RunStatus, SignalKey};
use crate::story::{Named, SagaCheck, StartSaga, StepFailed};

use super::{Fail, StoryRun};

impl StoryRun<'_, '_> {
    pub(super) async fn start(
        &self,
        saga: &Named,
        start: &StartSaga,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        self.config
            .model
            .0
            .saga_of(&saga.name, &saga.key)
            .map_err(|why| fail(why.to_string()))?;
        start(self.rt, &self.provided);
        self.settle().await
    }

    pub(super) async fn signal(
        &self,
        saga: &Named,
        key: &str,
        signal: &Name,
        value: &Val,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        self.config
            .model
            .0
            .saga_of(&saga.name, &saga.key)
            .map_err(|why| fail(why.to_string()))?;
        let signal = SignalKey {
            run: RunKey::new(saga.name.clone(), key),
            signal: signal.clone(),
        };
        self.rt.borrow_mut().signal(signal, value.clone());
        self.settle().await
    }

    pub(super) fn saga(
        &mut self,
        saga: &Named,
        key: &str,
        check: &SagaCheck,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        self.config
            .model
            .0
            .saga_of(&saga.name, &saga.key)
            .map_err(|why| fail(why.to_string()))?;
        let run = RunKey::new(saga.name.clone(), key);
        let inner = self.rt.borrow();
        let actual = inner.sagas.get(&run);
        if let Err((expected, actual)) = check(actual) {
            return Err(fail(format!(
                "{saga}\n  expected {expected}\n  actual   {actual}"
            )));
        }
        if matches!(actual, Some(RunStatus::Died(_))) {
            self.asserted_deaths.insert(run);
        }
        Ok(())
    }
}
