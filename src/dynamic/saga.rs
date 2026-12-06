//! Sagas, and the operations of external systems they and policies call.

use super::{Fault, Name, Val};
use crate::message::Exit;
use crate::resources::Resources;
use crate::runtime::Effects;
use crate::telemetry::SpanContext;
use std::any::TypeId;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

/// A saga run running: its output, or its rejection.
pub type SagaRun = Pin<Box<dyn Future<Output = Result<Val, Val>>>>;
/// A saga as one run holds it: start a run with a key and an input.
pub type SagaHandler = Rc<dyn Fn(Effects, String, Val) -> SagaRun>;
/// Builds a saga's handler for one run, over the run's resources.
pub type BuildSaga = Rc<dyn Fn(&mut Resources) -> Result<SagaHandler, Fault>>;

/// A saga: a process with steps and waits, keyed by what it is about. A run
/// waits for signals by their name.
#[derive(Clone)]
pub struct SagaSpec {
    pub(crate) name: Name,
    /// The Rust type it was lowered from.
    pub(crate) ty: Option<TypeId>,
    pub(crate) build: BuildSaga,
    /// Its handler records each run's span and count itself.
    pub(crate) observes_runs: bool,
}

impl std::fmt::Debug for SagaSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SagaSpec")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl SagaSpec {
    /// A saga named `name`, whose handler each run builds with `build`.
    pub fn new(
        name: impl Into<Name>,
        build: impl Fn(&mut Resources) -> Result<SagaHandler, Fault> + 'static,
    ) -> SagaSpec {
        SagaSpec {
            name: name.into(),
            ty: None,
            build: Rc::new(build),
            observes_runs: false,
        }
    }

    /// Its handler observes its own runs, as upstream's `Saga.toLayer`
    /// wraps every implementation in `observeRun`: it records each run's
    /// span (`Domain.saga`) and its count in `domain.runs` itself, so the
    /// runtime records neither. The handler is told what started the run
    /// instead ([`Effects::run_cause`](crate::effects::Effects::run_cause)),
    /// to link its span to and to keep the flow; what the run sends, calls
    /// and starts continues the span the host names with
    /// [`Effects::in_span`](crate::effects::Effects::in_span).
    #[must_use]
    pub fn observes_runs(mut self) -> SagaSpec {
        self.observes_runs = true;
        self
    }

    /// Its name.
    #[must_use]
    pub fn name(&self) -> &Name {
        &self.name
    }
}

/// How a host runs an external operation for real: given a call's arguments
/// and the span the call runs in (when a tracer records one), how the call
/// ends, or the fault of the host's adapter (which halts the run).
pub(crate) type DynAdapter =
    Rc<dyn Fn(Val, Option<SpanContext>) -> Pin<Box<dyn Future<Output = Adapted>>>>;

/// How a real call ended, or the fault of the adapter that ran it.
type Adapted = Result<Exit<Val, Val>, Fault>;

/// The adapter of an external operation: how each call to it runs for real.
/// A story records each call, and asserts it with `call`, then `returned`,
/// `failed` or `died`.
#[derive(Clone)]
pub struct OperationAdapter {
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
    pub fn new<F, Fut>(adapter: F) -> OperationAdapter
    where
        F: Fn(Val) -> Fut + 'static,
        Fut: Future<Output = Adapted> + 'static,
    {
        OperationAdapter {
            call: Rc::new(move |args, _| Box::pin(adapter(args))),
            observes_calls: false,
        }
    }

    /// An adapter that observes its own calls, as upstream's
    /// `ExternalSystem.toLayer` wraps every implementation in `observeOps`:
    /// it records each call's span (`Domain.external`) and its count in
    /// `domain.external.calls` itself, so the runtime records neither. It is
    /// given the call's arguments and the span of the task making the call
    /// (when a tracer records one), which its own span continues.
    pub fn observing<F, Fut>(adapter: F) -> OperationAdapter
    where
        F: Fn(Val, Option<SpanContext>) -> Fut + 'static,
        Fut: Future<Output = Adapted> + 'static,
    {
        OperationAdapter {
            call: Rc::new(move |args, span| Box::pin(adapter(args, span))),
            observes_calls: true,
        }
    }
}

/// What started a saga run: the flow it belongs to, and the span that
/// started it, which the run's span links to (upstream's `RunCause`, Saga.ts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunCause {
    /// The starter's flow, or one named after the run's key when it had none.
    pub correlation_id: String,
    /// The span it was started in, when a tracer recorded one.
    pub trace: Option<SpanContext>,
}

/// An operation of an external system that a model defined at run time
/// calls: a typed one needs no declaration, its type names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperationSpec {
    pub(crate) system: Name,
    pub(crate) name: Name,
}

impl OperationSpec {
    /// The operation `name` of the system `system`: `FraudCheck.score`.
    pub fn new(system: impl Into<Name>, name: impl Into<Name>) -> OperationSpec {
        OperationSpec {
            system: system.into(),
            name: name.into(),
        }
    }

    /// The operation, as a call or a story names it.
    #[must_use]
    pub fn operation(&self) -> OperationRef {
        OperationRef::new(self.system.clone(), self.name.clone())
    }

    /// Whether `operation` is this one.
    pub(crate) fn is(&self, operation: &OperationRef) -> bool {
        self.system == operation.system && self.name == operation.name
    }
}

/// What a story stubs or adapts an external operation by, and a call to it
/// is matched by: a typed operation by its Rust type, one of a model defined
/// at run time by its system and name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum OperationKey {
    Type(TypeId),
    Named { system: Name, name: Name },
}

impl OperationKey {
    /// The key of the typed operation `O`.
    pub(crate) fn of<O: 'static>() -> OperationKey {
        OperationKey::Type(TypeId::of::<O>())
    }
}

/// An external operation as a call names it: what a story stubs or adapts
/// it by, its system and name, and how a step of a story names it.
#[derive(Clone, Debug)]
pub struct OperationRef {
    pub(crate) key: OperationKey,
    pub(crate) system: Name,
    pub(crate) name: Name,
    /// How a suggested step names it: a typed operation by its type
    /// (`Score`), one of a model defined at run time by its full name.
    pub(crate) shown: Name,
}

impl OperationRef {
    /// The operation `name` of the system `system`, as a model defined at
    /// run time declares it ([`OperationSpec`]): its full name
    /// (`FraudCheck.score`) is what a story stubs or adapts it by.
    pub fn new(system: impl Into<Name>, name: impl Into<Name>) -> OperationRef {
        let (system, name) = (system.into(), name.into());
        OperationRef {
            key: OperationKey::Named {
                system: system.clone(),
                name: name.clone(),
            },
            shown: Name::new(&format!("{system}.{name}")),
            system,
            name,
        }
    }

    /// Its system.
    #[must_use]
    pub fn system(&self) -> &Name {
        &self.system
    }

    /// Its name in its system.
    #[must_use]
    pub fn name(&self) -> &Name {
        &self.name
    }

    /// `System.operation`.
    #[must_use]
    pub fn full_name(&self) -> String {
        format!("{}.{}", self.system, self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::OperationRef;

    #[test]
    fn an_operation_is_its_system_and_name_not_its_full_name() {
        let (left, right) = (OperationRef::new("A.b", "c"), OperationRef::new("A", "b.c"));
        assert_eq!(left.full_name(), right.full_name());
        assert_ne!(left.key, right.key);
        assert_eq!(OperationRef::new("A", "b.c").key, right.key);
    }
}
