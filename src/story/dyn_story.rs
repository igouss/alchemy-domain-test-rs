//! What a story of a model defined at run time sets up: the operations it
//! answers itself, the adapters of the others, and how its reports read.

use crate::dynamic::{OperationAdapter, OperationRef};
use std::rc::Rc;

use super::{Dialect, Story};

impl Story {
    /// Fake an external operation of a model defined at run time: each call
    /// to it waits until the story answers it with `succeed`, `fail` or `die`.
    #[must_use]
    pub fn stub_operation(self, operation: &OperationRef) -> Story {
        self.wired(|wiring| wiring.stub(operation.key.clone()))
    }

    /// Run an external operation of a model defined at run time for real,
    /// through this adapter (see [`OperationAdapter`]). The story records
    /// each call, and asserts it with `call`, then `returned`, `failed` or `died`.
    #[must_use]
    pub fn adapt_operation(self, operation: &OperationRef, adapter: OperationAdapter) -> Story {
        self.wired(|wiring| wiring.adapt(operation.key.clone(), adapter))
    }

    /// Write reports in another dialect: how values are shown, and what the
    /// steps a report suggests are called.
    #[must_use]
    pub fn dialect(mut self, dialect: impl Dialect) -> Story {
        Rc::make_mut(&mut self.config).dialect = Rc::new(dialect);
        self
    }
}
