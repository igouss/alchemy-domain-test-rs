use crate::block::Name;
use crate::dynamic::{Key, Val};
use crate::runtime::SagaEntry;
use crate::saga::{SagaExpected, SagaStatus};
use crate::story::report::Compared;
use crate::story::{ModelStep, Step};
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
        self.step(Step::Model(ModelStep::Signal { saga, key: key.to_string(), signal, value }))
    }

    /// A `saga` step: the run is where `expected` says, as `status` reads where it is.
    pub(in crate::story) fn saga_check<O: PartialEq + 'static, R: PartialEq + 'static>(
        self,
        saga: Key,
        key: &str,
        expected: SagaExpected<O, R>,
        status: impl Fn(Option<&SagaEntry>) -> SagaStatus<O, R> + 'static,
        written: fn(&SagaExpected<O, R>) -> String,
    ) -> Self {
        let tag = expected.tag();
        self.step(Step::Model(ModelStep::Saga {
            saga,
            key: key.to_string(),
            status: tag,
            check: Rc::new(move |run| {
                let actual = status(run);
                if expected.matches(&actual) {
                    return Ok(());
                }
                let actual = written(&SagaExpected::Is(actual));
                Err(Compared { expected: written(&expected), actual })
            }),
        }))
    }
}
