//! A story by name's steps about sagas: `start`, `signal` and `saga`.

use crate::block::Name;
use crate::dynamic::{Key, Val};
use crate::saga::{SagaExpected, SagaStatus};
use crate::story::{DynStory, Step};

impl DynStory {
    /// Start a saga run from outside the model (a policy starts the ones the
    /// model's events cause).
    pub(crate) fn start(self, saga: impl Into<Name>, key: &str, input: Val) -> Self {
        self.step(Step::Start { saga: Key::named(saga), key: key.to_string(), input })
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
        self.saga_on(Key::named(saga), key, expected.into())
    }

    pub(in crate::story) fn saga_on(
        self,
        saga: Key,
        key: &str,
        expected: SagaExpected<Val, Val>,
    ) -> Self {
        let shown = expected.clone();
        self.saga_check(saga, key, &shown, move |run| {
            let actual = SagaStatus::held(run);
            if expected.matches(&actual) { Ok(()) } else { Err(format!("{actual:?}")) }
        })
    }
}
