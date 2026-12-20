//! What records a run's telemetry: a [`Tracer`] for spans and a [`Meter`]
//! for metrics, and the metrics upstream's `Telemetry` module declares.

use super::{
    AttributeKey, AttributeValue, Attributes, MetricAttributes, SpanContext, SpanExit, SpanStart,
};
use crate::Timestamp;
use std::fmt;

/// Records spans. The runtime starts a span, annotates it, adds its events
/// and ends it, each through the context the tracer minted for it: a
/// tracer in memory ([`Recorder`](super::Recorder)), or one that forwards
/// to another language's tracer, which mints the ids.
///
/// Every method is called on the run's one thread, as the run goes.
/// See [`Recorder`'s example](crate::telemetry::Recorder#examples).
pub trait Tracer {
    /// Start a span: the context that names it from now on. A span without
    /// a parent starts a trace of its own.
    ///
    /// `None` when the tracer does not record it: the runtime then has no
    /// span there, as with no tracer at all. Nothing annotates or ends it,
    /// and the work it would have stood for continues no span.
    fn start(&self, span: SpanStart) -> Option<SpanContext>;

    /// Set an attribute of an open span, replacing the one of its key.
    fn attribute(&self, span: &SpanContext, key: AttributeKey, value: AttributeValue);

    /// Add an event to an open span: a committed event's tag, at its commit
    /// time, with its position on its stream.
    fn event(&self, span: &SpanContext, name: &str, at: Timestamp, attributes: Attributes);

    /// End a span. Each span the runtime starts it ends once.
    fn end(&self, span: &SpanContext, at: Timestamp, exit: SpanExit);
}

/// A counter upstream's `Telemetry` module declares.
/// See [`Recorder`'s example](crate::telemetry::Recorder#examples).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Counter {
    /// Commands handled, by `domain.aggregate`, `domain.command` and `domain.outcome`.
    Commands,
    /// Events committed, by `domain.aggregate` and `domain.event`.
    Events,
    /// Policy, view, projection and saga runs, by `domain.kind`,
    /// `domain.consumer` and `domain.outcome`.
    Runs,
    /// Queries run, by `domain.query` and `domain.outcome`.
    Queries,
    /// Calls to external systems, by `domain.system`, `domain.operation` and `domain.outcome`.
    ExternalCalls,
}

impl Counter {
    /// Its name, as upstream's: `domain.commands`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Counter::Commands => "domain.commands",
            Counter::Events => "domain.events",
            Counter::Runs => "domain.runs",
            Counter::Queries => "domain.queries",
            Counter::ExternalCalls => "domain.external.calls",
        }
    }
}

impl AsRef<str> for Counter {
    fn as_ref(&self) -> &str {
        self.name()
    }
}

impl fmt::Display for Counter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A histogram upstream's `Telemetry` module declares.
/// See [`Recorder`'s example](crate::telemetry::Recorder#examples).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Histogram {
    /// Milliseconds to decide and commit a command, by `domain.aggregate`
    /// and `domain.command`. A story's clock stands still while a command is
    /// decided: always 0 there, as under upstream's test clock.
    CommandDuration,
    /// Milliseconds from an event's commit to a policy or projection
    /// handling it, by `domain.kind` and `domain.consumer`.
    Lag,
    /// Inputs per projection batch, by `domain.consumer`.
    ProjectionBatchSize,
}

impl Histogram {
    /// Its name, as upstream's: `domain.lag`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Histogram::CommandDuration => "domain.command.duration",
            Histogram::Lag => "domain.lag",
            Histogram::ProjectionBatchSize => "domain.projection.batch_size",
        }
    }
}

impl AsRef<str> for Histogram {
    fn as_ref(&self) -> &str {
        self.name()
    }
}

impl fmt::Display for Histogram {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Records metrics: each update with its attributes exactly as upstream's
/// `Telemetry.record` gives them. See [`Recorder`'s example](crate::telemetry::Recorder#examples).
pub trait Meter {
    /// Add to a counter (by one, for every counter the runtime keeps).
    fn add(&self, counter: Counter, value: u64, attributes: MetricAttributes);

    /// Record an observation of a histogram: every one the runtime keeps
    /// observes a whole number (of milliseconds, or of inputs).
    fn record(&self, histogram: Histogram, value: u64, attributes: MetricAttributes);
}
