//! A dynamic story's steps about sagas: `start`, `signal` and `saga`.

use crate::block::Name;
use crate::dynamic::{Key, Val};
use crate::runtime::RunStatus;
use crate::saga::SagaExpected;
use crate::story::Step;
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

    /// A `saga` step: `check` says where the run is (as the report shows
    /// it) when it is not where `expected` says.
    pub(in crate::story) fn saga_check<O: Debug, R: Debug>(
        self,
        saga: Key,
        key: &str,
        expected: &SagaExpected<O, R>,
        check: impl Fn(Option<&RunStatus>) -> Result<(), String> + 'static,
    ) -> Self {
        let wanted = format!("{expected:?}");
        self.step(Step::Saga {
            saga,
            key: key.to_string(),
            status: expected.tag(),
            check: Rc::new(move |run| check(run).map_err(|actual| (wanted.clone(), actual))),
        })
    }
}
