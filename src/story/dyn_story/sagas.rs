//! A dynamic story's steps about sagas.

use crate::block::Name;
use crate::dynamic::{Key, Val};
use crate::runtime::RunStatus;
use crate::saga::{SagaExpected, SagaStatus};
use crate::story::Step;
use crate::story::report::Compared;
use std::fmt::Debug;
use std::rc::Rc;

use super::DynStory;

impl DynStory {
    pub(in crate::story) fn signal_on(
        self,
        saga: Key,
        key: &str,
        signal: Name,
        value: Val,
    ) -> Self {
        self.step(Step::Signal { saga, key: key.to_string(), signal, value })
    }

    /// A `saga` step: the run is where `expected` says, as `status` reads where it is.
    pub(in crate::story) fn saga_check<
        O: Debug + PartialEq + 'static,
        R: Debug + PartialEq + 'static,
    >(
        self,
        saga: Key,
        key: &str,
        expected: SagaExpected<O, R>,
        status: impl Fn(Option<&RunStatus>) -> SagaStatus<O, R> + 'static,
    ) -> Self {
        let tag = expected.tag();
        self.step(Step::Saga {
            saga,
            key: key.to_string(),
            status: tag,
            check: Rc::new(move |run| {
                let actual = status(run);
                if expected.matches(&actual) {
                    return Ok(());
                }
                Err(Compared { expected: format!("{expected:?}"), actual: format!("{actual:?}") })
            }),
        })
    }
}
