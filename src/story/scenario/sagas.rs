//! A story's steps about sagas: `start`, `signal` and `saga`.

use crate::dynamic::{Name, Val};
use crate::saga::{Saga, SagaExpected, Signal, saga_status};
use crate::story::Named;

use super::Scenario;

impl<Last> Scenario<Last> {
    /// Start a saga run from outside the model (a policy starts the ones the model's events cause).
    pub fn start<S: Saga>(self, key: &str, input: S::Input) -> Self {
        self.then_do(|steps| steps.start_on(Named::saga::<S>(), key, Val::new(input)))
    }

    /// Complete a signal a saga run waits on, then let it run.
    pub fn signal<S: Saga, G: Signal>(self, key: &str, value: G::Value) -> Self {
        self.then_do(|steps| {
            steps.signal_on(
                Named::saga::<S>(),
                key,
                Name::of_static(G::NAME),
                Val::new(value),
            )
        })
    }

    /// Check where a saga run is: a [`SagaStatus`](crate::saga::SagaStatus), or [`SagaExpected::Died`]
    /// for a death with any defect. A run that dies fails the story unless a
    /// step asserts its death.
    pub fn saga<S: Saga>(
        self,
        key: &str,
        expected: impl Into<SagaExpected<S::Output, S::Rejection>>,
    ) -> Self {
        let expected = expected.into();
        let shown = expected.clone();
        self.then_do(|steps| {
            steps.saga_check(Named::saga::<S>(), key, &shown, move |run| {
                let actual = saga_status::<S>(run);
                expected
                    .matches(&actual)
                    .then_some(())
                    .ok_or_else(|| format!("{actual:?}"))
            })
        })
    }
}
