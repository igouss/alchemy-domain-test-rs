use crate::block::Name;
use crate::dynamic::{Key, Val};
use crate::saga::{SagaExpected, SagaStatus};
use crate::story::{DynStory, ModelStep, Step};

impl DynStory {
    /// Start a saga run from outside the model (a policy starts the ones the
    /// model's events cause).
    pub(crate) fn start(self, saga: impl Into<Name>, key: &str, input: Val) -> Self {
        self.step(Step::Model(ModelStep::Start {
            saga: Key::named(saga),
            key: key.to_string(),
            input,
        }))
    }

    /// Complete a signal a saga run waits on, then let it run.
    pub(crate) fn signal(
        self,
        saga: impl Into<Name>,
        key: &str,
        signal: impl Into<Name>,
        value: Val,
    ) -> Self {
        self.signal_on(Key::named(saga), key, signal.into(), value)
    }

    /// Check where a saga run is: a [`SagaStatus`](crate::saga::SagaStatus), or [`SagaExpected::Died`]
    /// for a death with any defect. A run that dies fails the story unless a
    /// step asserts its death.
    pub(crate) fn saga(
        self,
        saga: impl Into<Name>,
        key: &str,
        expected: impl Into<SagaExpected<Val, Val>>,
    ) -> Self {
        let written = |expected: &SagaExpected<Val, Val>| {
            expected.written(
                |output| output.code().to_string(),
                |rejection| rejection.code().to_string(),
            )
        };
        self.saga_check(Key::named(saga), key, expected.into(), SagaStatus::held, written)
    }
}
