//! How a run is set up around its model: how each external operation is
//! answered, who runs it, the rules it holds its commits to, and what
//! records its telemetry. A story and a host builder set it up alike.

use crate::dynamic::{OperationAdapter, OperationKey};
use crate::telemetry::{Instruments, Meter, SpanContext, Tracer};
use std::collections::HashMap;
use std::rc::Rc;

use super::Rules;

/// How a run is set up around its model: see [the module](self).
#[derive(Clone, Default)]
pub(crate) struct Wiring {
    /// How each external operation is answered, by the key it is called
    /// by: a call to one that is in none dies.
    operations: HashMap<OperationKey, Wired>,
    /// Who runs the model, as a call nothing answers says.
    pub runner: Runner,
    /// Whether each commit is held to its aggregate's rules: `Verify` holds
    /// every one, a story or a host none unless told to enforce invariants.
    pub rules: Rules,
    /// What each run records its telemetry with: nothing, by default.
    pub instruments: Instruments,
}

/// How calls to an external operation are answered.
#[derive(Clone)]
pub(crate) enum Wired {
    /// The story answers each one.
    Stubbed,
    /// Each one runs through this adapter.
    Adapted(OperationAdapter),
}

/// Who runs a model: a story (or `Verify`), or a host's embedder.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) enum Runner {
    #[default]
    Story,
    Host,
}

impl Runner {
    /// Why a call to an operation nothing answers dies, as its runner says it.
    pub(crate) fn unanswered(self) -> &'static str {
        match self {
            Runner::Story => "the story neither stubs it nor has an adapter for it",
            Runner::Host => "the host has no adapter for it",
        }
    }
}

impl Wiring {
    /// A host's: it answers no call itself, and says so of one nothing answers.
    pub(crate) fn hosted() -> Wiring {
        Wiring {
            runner: Runner::Host,
            ..Wiring::default()
        }
    }

    /// How calls to the operation of this key are answered, if they are.
    pub(crate) fn wired(&self, operation: &OperationKey) -> Option<&Wired> {
        self.operations.get(operation)
    }

    /// Whether the story answers each call to the operation of this key.
    pub(crate) fn stubs(&self, operation: &OperationKey) -> bool {
        matches!(self.wired(operation), Some(Wired::Stubbed))
    }

    /// The story answers each call to the operation, whatever adapter it
    /// is given.
    pub(crate) fn stub(&mut self, operation: OperationKey) {
        self.operations.insert(operation, Wired::Stubbed);
    }

    /// Each call to the operation runs through this adapter, in place of
    /// one it was given before, unless the story stubs it: a stub answers
    /// its calls whatever adapter it has.
    pub(crate) fn adapt(&mut self, operation: OperationKey, adapter: OperationAdapter) {
        if !self.stubs(&operation) {
            self.operations.insert(operation, Wired::Adapted(adapter));
        }
    }

    pub(crate) fn tracer(&mut self, tracer: impl Tracer + 'static) {
        self.instruments.tracer = Some(Rc::new(tracer));
    }

    pub(crate) fn meter(&mut self, meter: impl Meter + 'static) {
        self.instruments.meter = Some(Rc::new(meter));
    }

    /// Run in this span: what a step or a call starts continues it.
    pub(crate) fn continuing(&mut self, span: SpanContext) {
        self.instruments.continuing = Some(span);
    }

    /// Hold every command to its aggregates' invariants as it commits.
    pub(crate) fn enforce_invariants(&mut self) {
        self.rules = Rules::Enforced;
    }
}
