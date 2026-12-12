//! A story's steps about sagas: `start`, `signal` and `saga`.

use crate::context::CarriesFor;
use crate::dynamic::{Key, Name, Val};
use crate::saga::{Saga, SagaExpected, Signal, saga_status};
use crate::story::{Step, Story, WhiteBox};

impl<R, L, X> Story<R, L, X> {
    /// Start a saga run from outside the model (a policy starts the ones
    /// the model's events cause). The run is given the request contexts the
    /// saga declares, taken from what the story carries, and nothing else of
    /// it (see [`Saga::Context`]); one the story does not carry does not
    /// compile:
    ///
    /// ```compile_fail,E0277
    /// # use alchemy_domain_test::prelude::*;
    /// # use bank_domain::CurrentActor;
    /// /// Settles what an actor asks to settle.
    /// #[derive(Debug, Saga)]
    /// #[saga(context = CurrentActor)]
    /// struct Settle;
    ///
    /// #[story]
    /// fn main() {
    ///     let _ = Story::new().start(Settle, "s-1", ());
    ///     // error[E0277]: `Settle` needs `.provide(CurrentActor)` before it
    /// }
    /// ```
    pub fn start<S: Saga>(
        self,
        _: S,
        key: &str,
        input: impl Into<S::Input>,
    ) -> Story<WhiteBox, L, X>
    where
        X: CarriesFor<S::Context, S>,
    {
        let start = Step::Start {
            saga: Key::of::<S>(S::NAME),
            key: key.to_string(),
            input: Val::new(input.into()),
            carried: Some(self.carried.read_by::<S::Context, S>()),
        };
        self.then_do(|steps| steps.step(start))
    }

    /// Complete the signal `G` a saga run waits on, with `value`, then let it run.
    pub fn signal<S: Saga, G: Signal>(
        self,
        _: S,
        key: &str,
        _: G,
        value: impl Into<G::Value>,
    ) -> Story<WhiteBox, L, X> {
        let value = Val::new(value.into());
        self.then_do(|steps| {
            steps.signal_on(Key::of::<S>(S::NAME), key, Name::of_static(G::NAME), value)
        })
    }

    /// Check where a saga run is: a [`SagaStatus`](crate::saga::SagaStatus), or [`SagaExpected::Died`]
    /// for a death with any defect. A run that dies fails the story unless a
    /// step asserts its death.
    pub fn saga<S: Saga>(
        self,
        _: S,
        key: &str,
        expected: impl Into<SagaExpected<S::Output, S::Rejection>>,
    ) -> Story<WhiteBox, L, X> {
        let expected = expected.into();
        let shown = expected.clone();
        self.then_do(|steps| {
            steps.saga_check(Key::of::<S>(S::NAME), key, &shown, move |run| {
                let actual = saga_status::<S>(run);
                expected.matches(&actual).then_some(()).ok_or_else(|| format!("{actual:?}"))
            })
        })
    }
}
