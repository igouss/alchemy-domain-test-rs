use crate::dynamic::{OperationAdapter, OperationKey};
use crate::telemetry::{Instruments, Meter, SpanContext, Tracer, Tracing};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::rc::Rc;

use super::Rules;

/// Builder-order-independent telemetry configuration on [`Wiring`].
#[derive(Clone)]
struct TelemetryConfig {
    tracer: Option<Rc<dyn Tracer>>,
    meter: Option<Rc<dyn Meter>>,
    continuing: Option<SpanContext>,
    trace_views: bool,
}

impl Default for TelemetryConfig {
    fn default() -> Self {
        TelemetryConfig { tracer: None, meter: None, continuing: None, trace_views: true }
    }
}

/// How a run is set up around its model. A story and a host builder set it up alike.
#[derive(Clone, Default)]
pub(crate) struct Wiring {
    /// How each external operation is answered, by the key it is called
    /// by: a call to one that is in none dies.
    operations: HashMap<OperationKey, Wired>,
    /// Who runs the model, as a call nothing answers says.
    pub runner: Runner,
    pub rules: Rules,
    telemetry: TelemetryConfig,
    pub holding: Holding,
    /// Whether a policy's delivery that called an external system or had a command refused is
    /// delivered again, as delivery at least once may: `Verify`'s `redeliver`.
    pub redeliver: bool,
}

/// How long a run holds a projection's batch that is not full, unless a
/// read of the model takes it first.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) enum Holding {
    /// Until the story hands it over, as its step ends.
    #[default]
    Step,
    /// Until the deliveries that gave it end: a host never holds one past
    /// what set it off, nor does `Verify`.
    Cascade,
}

#[derive(Clone)]
pub(crate) enum Wired {
    /// The story answers each one.
    Stubbed,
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
    /// A host's: it answers no call itself, says so of one nothing answers,
    /// and holds no batch.
    pub(crate) fn hosted(&self) -> Wiring {
        Wiring { runner: Runner::Host, holding: Holding::Cascade, ..self.clone() }
    }

    pub(crate) fn wired(&self, operation: &OperationKey) -> Option<&Wired> {
        self.operations.get(operation)
    }

    pub(crate) fn stubs(&self, operation: &OperationKey) -> bool {
        matches!(self.wired(operation), Some(Wired::Stubbed))
    }

    /// The story answers each call to the operation, whatever adapter it
    /// is given.
    pub(crate) fn stub(&mut self, operation: OperationKey) {
        self.operations.insert(operation, Wired::Stubbed);
    }

    /// Each call to the operation runs through this adapter, in place of one given before; a stub
    /// still answers it.
    pub(crate) fn adapt(&mut self, operation: OperationKey, adapter: OperationAdapter) {
        match self.operations.entry(operation) {
            Entry::Occupied(mut entry) => {
                if !matches!(entry.get(), Wired::Stubbed) {
                    entry.insert(Wired::Adapted(adapter));
                }
            }
            Entry::Vacant(entry) => {
                entry.insert(Wired::Adapted(adapter));
            }
        }
    }

    pub(crate) fn instruments(&self) -> Instruments {
        Instruments {
            tracing: self.telemetry.tracer.as_ref().map(|tracer| Tracing {
                tracer: tracer.clone(),
                continuing: self.telemetry.continuing.clone(),
                trace_views: self.telemetry.trace_views,
            }),
            meter: self.telemetry.meter.clone(),
        }
    }

    pub(crate) fn clear_telemetry(&mut self) {
        self.telemetry = TelemetryConfig::default();
    }

    pub(crate) fn tracer(&mut self, tracer: impl Tracer + 'static) {
        self.telemetry.tracer = Some(Rc::new(tracer));
    }

    pub(crate) fn meter(&mut self, meter: impl Meter + 'static) {
        self.telemetry.meter = Some(Rc::new(meter));
    }

    /// Run in this span: what a step or a call starts continues it.
    pub(crate) fn continuing(&mut self, span: SpanContext) {
        self.telemetry.continuing = Some(span);
    }

    pub(crate) fn trace_views(&mut self, traced: bool) {
        self.telemetry.trace_views = traced;
    }

    pub(crate) fn enforce_invariants(&mut self) {
        self.rules.enforced = true;
    }
}
