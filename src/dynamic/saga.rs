use super::{Fault, Key, Val};
use crate::Exit;
use crate::block::Name;
use crate::resources::Resources;
use crate::runtime::Effects;
use crate::saga::Operation;
use crate::telemetry::SpanContext;
use std::any::TypeId;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

/// A saga run running: its output, or its rejection.
pub(crate) type SagaRun = Pin<Box<dyn Future<Output = Result<Val, Val>>>>;
/// A saga as one run holds it: start a run with a key and an input.
pub(crate) type SagaHandler = Rc<dyn Fn(Effects, String, Val) -> SagaRun>;
/// Builds a saga's handler for one run, over the run's resources.
pub(crate) type BuildSaga = Rc<dyn Fn(&mut Resources) -> Result<SagaHandler, Fault>>;

/// A saga: a process with steps and waits, keyed by what it is about. A run
/// waits for signals by their name.
#[derive(Clone)]
pub(crate) struct SagaSpec {
    pub(crate) name: Name,
    /// The Rust type it was lowered from.
    pub(crate) ty: Option<TypeId>,
    pub(crate) build: BuildSaga,
    /// Its handler records each run's span and count itself.
    pub(crate) observes_runs: bool,
}

impl std::fmt::Debug for SagaSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SagaSpec").field("name", &self.name).finish_non_exhaustive()
    }
}

impl SagaSpec {
    pub(crate) fn new(
        name: impl Into<Name>,
        build: impl Fn(&mut Resources) -> Result<SagaHandler, Fault> + 'static,
    ) -> SagaSpec {
        SagaSpec { name: name.into(), ty: None, build: Rc::new(build), observes_runs: false }
    }
}

/// How a real call ended, or the fault of the adapter that ran it.
pub(super) type Adapted = Result<Exit<Val, Val>, Fault>;
pub(crate) type DynAdapter =
    Rc<dyn Fn(Val, Option<SpanContext>) -> Pin<Box<dyn Future<Output = Adapted>>>>;

/// The adapter of an external operation: how each call to it runs for real.
/// A story records each call, and asserts it with `call`, then `returned`,
/// `failed` or `died`.
#[derive(Clone)]
pub(crate) struct OperationAdapter {
    pub(crate) call: DynAdapter,
    /// It records each call's span and count itself (upstream's
    /// `observeOps`): the runtime records neither, and runs it in the
    /// caller's span rather than a call span of its own.
    pub(crate) observes_calls: bool,
}

impl std::fmt::Debug for OperationAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OperationAdapter")
            .field("observes_calls", &self.observes_calls)
            .finish_non_exhaustive()
    }
}

impl OperationAdapter {
    /// An adapter given each call's arguments: how the call ends, or the
    /// fault of the host's adapter, which halts the run.
    pub(crate) fn new<F, Fut>(adapter: F) -> OperationAdapter
    where
        F: Fn(Val) -> Fut + 'static,
        Fut: Future<Output = Adapted> + 'static,
    {
        OperationAdapter {
            call: Rc::new(move |args, _| Box::pin(adapter(args))),
            observes_calls: false,
        }
    }
}

/// What a story stubs or adapts an external operation by, and a call to it
/// is matched by: a typed operation by its Rust type, one of a model defined
/// at run time by its system and name.
/// A typed key and a named one are never equal, as a [`Key`](super::Key)'s are not.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct OperationKey {
    pub(crate) system: Name,
    pub(crate) operation: Key,
}

impl OperationKey {
    pub(crate) fn of<O: Operation>() -> OperationKey {
        OperationKey {
            system: Name::of_static(O::SYSTEM),
            operation: Key::Typed { name: Name::of_static(O::NAME), ty: TypeId::of::<O>() },
        }
    }

    pub(crate) fn system(&self) -> &Name {
        &self.system
    }

    pub(crate) fn name(&self) -> &Name {
        self.operation.name()
    }
}

/// An external operation as a call names it.
#[derive(Clone, Debug)]
pub(crate) struct OperationRef {
    pub(crate) key: OperationKey,
    /// How a suggested step names it: a typed operation by its type
    /// (`Score`), one of a model defined at run time by its full name.
    pub(crate) shown: Name,
}

impl OperationRef {
    /// `System.operation`.
    #[must_use]
    pub(crate) fn full_name(&self) -> String {
        format!("{}.{}", self.key.system(), self.key.name())
    }
}
