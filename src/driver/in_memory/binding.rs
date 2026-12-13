//! What only the JavaScript binding asks of the in-memory driver: an operation of a model defined
//! at run time, stubbed or adapted.

use crate::InMemory;
use crate::dynamic::{OperationAdapter, OperationRef};

impl InMemory {
    /// Fake an external operation of a model defined at run time: each call
    /// to it waits until the story answers it with `succeed`, `fail` or `die`.
    #[must_use]
    pub(crate) fn stub_operation(self, operation: &OperationRef) -> InMemory {
        self.wired(|wiring| wiring.stub(operation.key.clone()))
    }

    /// Run an external operation of a model defined at run time for real,
    /// through this adapter (see [`OperationAdapter`]).
    #[must_use]
    pub(crate) fn adapt_operation(
        self,
        operation: &OperationRef,
        adapter: OperationAdapter,
    ) -> InMemory {
        self.wired(|wiring| wiring.adapt(operation.key.clone(), adapter))
    }
}
