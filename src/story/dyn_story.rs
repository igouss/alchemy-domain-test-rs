//! What a story of a model defined at run time sets up: the operations it
//! answers itself, the adapters of the others, and how its reports read.

use crate::dynamic::{OperationAdapter, OperationRef};
use std::rc::Rc;

use super::{Dialect, Story};

mod sealed {
    /// Only a [`Story`](crate::story::Story) is set up this way.
    pub trait Sealed {}
    impl Sealed for crate::story::Story {}
}

/// A [`Story`] of a model defined at run time: it stubs or adapts an
/// operation by its [`OperationRef`], and writes its reports in the dialect
/// of the language the model was defined in.
pub trait DynStory: sealed::Sealed + Sized {
    /// Fake an external operation: each call to it waits until the story
    /// answers it with `succeed`, `fail` or `die`.
    #[must_use]
    fn stub_operation(self, operation: &OperationRef) -> Story;

    /// Run an external operation for real, through this adapter (see
    /// [`OperationAdapter`]). The story records each call, and asserts it
    /// with `call`, then `returned`, `failed` or `died`.
    #[must_use]
    fn adapt_operation(self, operation: &OperationRef, adapter: OperationAdapter) -> Story;

    /// Write reports in another dialect: how values are shown, and what the
    /// steps a report suggests are called.
    #[must_use]
    fn dialect(self, dialect: impl Dialect) -> Story;
}

impl DynStory for Story {
    fn stub_operation(self, operation: &OperationRef) -> Story {
        self.wired(|wiring| wiring.stub(operation.key.clone()))
    }

    fn adapt_operation(self, operation: &OperationRef, adapter: OperationAdapter) -> Story {
        self.wired(|wiring| wiring.adapt(operation.key.clone(), adapter))
    }

    fn dialect(mut self, dialect: impl Dialect) -> Story {
        Rc::make_mut(&mut self.config).dialect = Rc::new(dialect);
        self
    }
}
