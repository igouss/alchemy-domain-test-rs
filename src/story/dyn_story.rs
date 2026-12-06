//! What a story of a model defined at run time sets up: the operations it
//! answers itself, the adapters of the others, and how its reports read.

use crate::dynamic::{Fault, OperationRef, Val};
use crate::message::Exit;
use crate::runtime::Adapter;
use crate::telemetry::SpanContext;
use std::future::Future;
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

    /// Run an external operation for real, through this adapter: how the
    /// call ends, or the fault of the host's adapter, which halts the run.
    /// The story records each call, and asserts it with `call`, then
    /// `returned`, `failed` or `died`.
    #[must_use]
    fn adapt_operation<F, Fut>(self, operation: &OperationRef, adapter: F) -> Story
    where
        F: Fn(Val) -> Fut + 'static,
        Fut: Future<Output = Result<Exit<Val, Val>, Fault>> + 'static;

    /// Run an external operation for real through an adapter that observes
    /// its own calls, as upstream's `ExternalSystem.toLayer` wraps every
    /// implementation in `observeOps`: it records each call's span
    /// (`Domain.external`) and its count in `domain.external.calls` itself,
    /// so the runtime records neither. It is given the call's arguments and
    /// the span of the task making the call (when a tracer records one),
    /// which its own span continues. The story records and asserts each call
    /// as [`adapt_operation`](Self::adapt_operation)'s.
    #[must_use]
    fn adapt_operation_observing<F, Fut>(self, operation: &OperationRef, adapter: F) -> Story
    where
        F: Fn(Val, Option<SpanContext>) -> Fut + 'static,
        Fut: Future<Output = Result<Exit<Val, Val>, Fault>> + 'static;

    /// Write reports in another dialect: how values are shown, and what the
    /// steps a report suggests are called.
    #[must_use]
    fn dialect(self, dialect: impl Dialect) -> Story;
}

impl DynStory for Story {
    fn stub_operation(mut self, operation: &OperationRef) -> Story {
        Rc::make_mut(&mut self.config)
            .wiring
            .stubbed
            .insert(operation.key.clone());
        self
    }

    fn adapt_operation<F, Fut>(mut self, operation: &OperationRef, adapter: F) -> Story
    where
        F: Fn(Val) -> Fut + 'static,
        Fut: Future<Output = Result<Exit<Val, Val>, Fault>> + 'static,
    {
        let adapter = Adapter {
            call: Rc::new(move |args, _| Box::pin(adapter(args))),
            observes_calls: false,
        };
        Rc::make_mut(&mut self.config)
            .wiring
            .adapters
            .insert(operation.key.clone(), adapter);
        self
    }

    fn adapt_operation_observing<F, Fut>(mut self, operation: &OperationRef, adapter: F) -> Story
    where
        F: Fn(Val, Option<SpanContext>) -> Fut + 'static,
        Fut: Future<Output = Result<Exit<Val, Val>, Fault>> + 'static,
    {
        let adapter = Adapter {
            call: Rc::new(move |args, span| Box::pin(adapter(args, span))),
            observes_calls: true,
        };
        Rc::make_mut(&mut self.config)
            .wiring
            .adapters
            .insert(operation.key.clone(), adapter);
        self
    }

    fn dialect(mut self, dialect: impl Dialect) -> Story {
        Rc::make_mut(&mut self.config).dialect = Rc::new(dialect);
        self
    }
}
