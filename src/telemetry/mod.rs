//! Telemetry: the spans and metrics a run of a model records, as upstream's
//! engine records them (Telemetry.ts, and its spans in Kernel.ts, Model.ts,
//! Saga.ts, ExternalSystem.ts and Query.ts).
//!
//! A story records nothing unless the model it runs on is given a [`Tracer`]
//! or a [`Meter`] ([`InMemory::tracer`](crate::InMemory::tracer),
//! [`InMemory::meter`](crate::InMemory::meter), or both at once with
//! [`InMemory::telemetry`](crate::InMemory::telemetry)); without
//! them it builds no span and no attribute. `Verify` never records any.
//!
//! - Each command sent is a [`SpanName::Send`] (client), whose child the
//!   [`SpanName::Decide`] (server) decides and commits it; each event it
//!   commits is an event of the decide span. What a commit causes continues
//!   its trace: a policy's reaction is the decide span's child, and what the
//!   policy sends and calls are the policy span's.
//! - Work that runs later starts a trace of its own and links to its cause:
//!   a scheduled command's decide links to the span that scheduled it, a saga
//!   run to the span that started it, a projection batch to the decide span
//!   of each input.
//! - The correlation id names a flow: a story's command's is its own id, and
//!   every command a reaction to it sends (and schedules, and every saga run
//!   it starts and what that run sends) keeps it. Spans carry it as
//!   `domain.correlation_id`, and an event's
//!   [`Envelope`](crate::Envelope) has it.
//! - A handler annotates the span the runtime runs it in:
//!   [`Cx::annotate`](crate::Cx::annotate) in `decide`,
//!   [`Effects::annotate`](crate::Effects::annotate) in a policy
//!   or saga, [`Ask::annotate`](crate::query::Ask::annotate) in a query.
//!   Nothing from a payload is recorded unless a handler annotates it.
//!
//! A story runs once per order of its concurrent work, and every run is
//! traced, each its own set of traces, as upstream's story traces each
//! replay under one tracer. A [`Recorder`] keeps all of them.

mod attribute;
mod instruments;
mod name;
mod recorder;
mod span;

pub use attribute::{AttributeKey, AttributeValue, Attributes, DomainAttribute, MetricAttributes};
pub use instruments::{Counter, Histogram, Meter, Tracer};
pub use name::{Decider, ParseSpanNameError, SpanName};
pub use recorder::{NotOne, RecordedSpan, Recorder, SpanEvent, SpanStatus};
pub use span::{Link, SpanContext, SpanExit, SpanId, SpanKind, SpanStart, TraceId};

use crate::Timestamp;
use std::rc::Rc;

/// Tracing configuration for a run that records spans.
#[derive(Clone)]
pub(crate) struct Tracing {
    pub tracer: Rc<dyn Tracer>,
    /// The span the story runs in: what its steps start continues it.
    /// `None`: each starts a trace of its own.
    pub continuing: Option<SpanContext>,
    /// Whether a view's fold of an event is traced (upstream's `telemetry: {
    /// views }` where a model is hosted, Telemetry.ts).
    pub trace_views: bool,
}

#[derive(Clone, Default)]
pub(crate) struct Instruments {
    pub tracing: Option<Tracing>,
    pub meter: Option<Rc<dyn Meter>>,
}

/// A span the runtime started and has not ended: where a handler's
/// annotations go.
#[derive(Clone)]
pub(crate) struct ActiveSpan {
    tracer: Rc<dyn Tracer>,
    context: SpanContext,
}

impl ActiveSpan {
    pub(crate) fn new(tracer: Rc<dyn Tracer>, context: SpanContext) -> ActiveSpan {
        ActiveSpan { tracer, context }
    }

    pub(crate) fn context(&self) -> &SpanContext {
        &self.context
    }

    pub(crate) fn set(&self, key: impl Into<AttributeKey>, value: impl Into<AttributeValue>) {
        self.tracer.attribute(&self.context, key.into(), value.into());
    }

    pub(crate) fn event(&self, name: &str, at: Timestamp, attributes: Attributes) {
        self.tracer.event(&self.context, name, at, attributes);
    }

    pub(crate) fn end(&self, at: Timestamp, exit: SpanExit) {
        self.tracer.end(&self.context, at, exit);
    }
}

/// Annotate the span a handler runs in, if one is recorded: the value is
/// made only then, so a handler run with no tracer never reads it.
pub(crate) fn annotate(
    span: Option<&ActiveSpan>,
    key: impl Into<AttributeKey>,
    value: impl Into<AttributeValue>,
) {
    if let Some(span) = span {
        span.set(key, value);
    }
}
