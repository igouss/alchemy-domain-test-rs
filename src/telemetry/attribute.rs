//! What a span and a metric are annotated with: keys (the runtime's own
//! `domain.*` ones, or a handler's) and values.

use crate::{Int, Str};
use std::borrow::Cow;
use std::fmt;
use std::hash::{Hash, Hasher};

/// The keys the runtime annotates spans and metrics with: upstream's
/// `domain.*` attributes. See [`Recorder`'s example](crate::telemetry::Recorder#examples).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum DomainAttribute {
    /// `domain.aggregate`: the aggregate a command, a rewrite or a compaction is on.
    Aggregate,
    /// `domain.batch`: how many inputs a view's or a projection's span consumed.
    Batch,
    /// `domain.command`: the command decided or scheduled.
    Command,
    /// `domain.command_id`: the id a command was sent under, or that recorded an event.
    CommandId,
    /// `domain.consumer`: the view, policy, projection or saga a run metric is about.
    Consumer,
    /// `domain.correlation_id`: the id a command shares with everything it caused.
    CorrelationId,
    /// `domain.correlation_ids`: every correlation id a projection's inputs carried.
    CorrelationIds,
    /// `domain.decision`: the decision a command was sent to.
    Decision,
    /// `domain.event`: the tag of the event delivered, or recorded.
    Event,
    /// `domain.events`: how many events a command recorded, or a compaction archives.
    Events,
    /// `domain.id`: the id of the aggregate instance.
    Id,
    /// `domain.key`: the key a policy, a view, a projection or a saga run is on.
    Key,
    /// `domain.kind`: the kind of block a run metric counts: `view`, `policy`, ...
    Kind,
    /// `domain.mode`: how a client read: `get` or `list`.
    Mode,
    /// `domain.operation`: the external operation called.
    Operation,
    /// `domain.outcome`: how it ended: `accepted`, a rejection's tag, `ok`, `failed`, ...
    Outcome,
    /// `domain.policy`: the policy reacting.
    Policy,
    /// `domain.projection`: the projection consuming.
    Projection,
    /// `domain.query`: the query asked.
    Query,
    /// `domain.query.rows`: how many rows a paged query's page holds.
    QueryRows,
    /// `domain.read`: the view or stream whose validator judges a read.
    Read,
    /// `domain.rewrite_id`: the id a rewrite runs under on its instance.
    RewriteId,
    /// `domain.saga`: the saga a run is of.
    Saga,
    /// `domain.seq`: an event's number on its stream.
    Seq,
    /// `domain.source`: the stream a delivered event came from: `Account/a-1`.
    Source,
    /// `domain.stream`: the stream a command was decided on, or an input came from.
    Stream,
    /// `domain.system`: the external system called.
    System,
    /// `domain.version`: the instance's version after the command's events.
    Version,
    /// `domain.view`: the view folding.
    View,
}

impl DomainAttribute {
    /// Its key, as upstream writes it: `domain.outcome`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            DomainAttribute::Aggregate => "domain.aggregate",
            DomainAttribute::Batch => "domain.batch",
            DomainAttribute::Command => "domain.command",
            DomainAttribute::CommandId => "domain.command_id",
            DomainAttribute::Consumer => "domain.consumer",
            DomainAttribute::CorrelationId => "domain.correlation_id",
            DomainAttribute::CorrelationIds => "domain.correlation_ids",
            DomainAttribute::Decision => "domain.decision",
            DomainAttribute::Event => "domain.event",
            DomainAttribute::Events => "domain.events",
            DomainAttribute::Id => "domain.id",
            DomainAttribute::Key => "domain.key",
            DomainAttribute::Kind => "domain.kind",
            DomainAttribute::Mode => "domain.mode",
            DomainAttribute::Operation => "domain.operation",
            DomainAttribute::Outcome => "domain.outcome",
            DomainAttribute::Policy => "domain.policy",
            DomainAttribute::Projection => "domain.projection",
            DomainAttribute::Query => "domain.query",
            DomainAttribute::QueryRows => "domain.query.rows",
            DomainAttribute::Read => "domain.read",
            DomainAttribute::RewriteId => "domain.rewrite_id",
            DomainAttribute::Saga => "domain.saga",
            DomainAttribute::Seq => "domain.seq",
            DomainAttribute::Source => "domain.source",
            DomainAttribute::Stream => "domain.stream",
            DomainAttribute::System => "domain.system",
            DomainAttribute::Version => "domain.version",
            DomainAttribute::View => "domain.view",
        }
    }
}

impl fmt::Display for DomainAttribute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A span attribute's key: one of the runtime's, or one a handler annotates
/// its span with (`cx.annotate("wallet.amount", ..)`). Keys are compared
/// by their text, as upstream's span keeps its attributes in one map: a
/// handler that annotates `domain.outcome` sets the runtime's.
/// See [`Recorder`'s example](crate::telemetry::Recorder#examples).
#[derive(Clone, Debug)]
pub enum AttributeKey {
    /// One of the runtime's `domain.*` keys.
    Domain(DomainAttribute),
    /// A key a handler annotates its span with: `wallet.amount`.
    Annotation(Cow<'static, str>),
}

impl AttributeKey {
    /// Its text: `domain.outcome`, or the handler's key.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            AttributeKey::Domain(key) => key.as_str(),
            AttributeKey::Annotation(key) => key,
        }
    }
}

impl PartialEq for AttributeKey {
    fn eq(&self, other: &AttributeKey) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for AttributeKey {}

impl Hash for AttributeKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

impl fmt::Display for AttributeKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl From<DomainAttribute> for AttributeKey {
    fn from(key: DomainAttribute) -> AttributeKey {
        AttributeKey::Domain(key)
    }
}

impl From<&str> for AttributeKey {
    fn from(key: &str) -> AttributeKey {
        AttributeKey::Annotation(Cow::Owned(key.to_string()))
    }
}

impl From<String> for AttributeKey {
    fn from(key: String) -> AttributeKey {
        AttributeKey::Annotation(Cow::Owned(key))
    }
}

impl From<Cow<'static, str>> for AttributeKey {
    fn from(key: Cow<'static, str>) -> AttributeKey {
        AttributeKey::Annotation(key)
    }
}

/// A span attribute's value, as OpenTelemetry's are.
/// See [`Recorder`'s example](crate::telemetry::Recorder#examples).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum AttributeValue {
    /// Text: a name, an id, a tag.
    String(Cow<'static, str>),
    /// A whole number: a count, a number on a stream.
    Int(i64),
    /// A floating-point number a handler annotates its span with.
    Float(f64),
    /// A flag a handler annotates its span with.
    Bool(bool),
    /// Several texts: `domain.correlation_ids`.
    Strings(Vec<String>),
}

impl fmt::Display for AttributeValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AttributeValue::String(text) => write!(f, "{text:?}"),
            AttributeValue::Int(value) => write!(f, "{value}"),
            AttributeValue::Float(value) => write!(f, "{value}"),
            AttributeValue::Bool(value) => write!(f, "{value}"),
            AttributeValue::Strings(texts) => write!(f, "{texts:?}"),
        }
    }
}

impl From<&str> for AttributeValue {
    fn from(text: &str) -> AttributeValue {
        AttributeValue::String(Cow::Owned(text.to_string()))
    }
}

impl From<String> for AttributeValue {
    fn from(text: String) -> AttributeValue {
        AttributeValue::String(Cow::Owned(text))
    }
}

impl From<&String> for AttributeValue {
    fn from(text: &String) -> AttributeValue {
        AttributeValue::String(Cow::Owned(text.clone()))
    }
}

impl From<Cow<'static, str>> for AttributeValue {
    fn from(text: Cow<'static, str>) -> AttributeValue {
        AttributeValue::String(text)
    }
}

impl From<i64> for AttributeValue {
    fn from(value: i64) -> AttributeValue {
        AttributeValue::Int(value)
    }
}

impl From<i32> for AttributeValue {
    fn from(value: i32) -> AttributeValue {
        AttributeValue::Int(value.into())
    }
}

impl From<u32> for AttributeValue {
    fn from(value: u32) -> AttributeValue {
        AttributeValue::Int(value.into())
    }
}

/// A count or a sequence number: OpenTelemetry's integers are `i64`, and
/// one past `i64::MAX` is kept as `i64::MAX`.
impl From<u64> for AttributeValue {
    fn from(value: u64) -> AttributeValue {
        AttributeValue::Int(i64::try_from(value).unwrap_or(i64::MAX))
    }
}

/// A count: one past `i64::MAX` is kept as `i64::MAX`.
impl From<usize> for AttributeValue {
    fn from(value: usize) -> AttributeValue {
        AttributeValue::Int(i64::try_from(value).unwrap_or(i64::MAX))
    }
}

impl From<f64> for AttributeValue {
    fn from(value: f64) -> AttributeValue {
        AttributeValue::Float(value)
    }
}

impl From<bool> for AttributeValue {
    fn from(value: bool) -> AttributeValue {
        AttributeValue::Bool(value)
    }
}

impl From<Vec<String>> for AttributeValue {
    fn from(texts: Vec<String>) -> AttributeValue {
        AttributeValue::Strings(texts)
    }
}

/// A known `Int`'s value. A handler annotates only where a tracer records
/// it (a story), never in a proof, where the value is symbolic.
impl From<Int> for AttributeValue {
    fn from(value: Int) -> AttributeValue {
        AttributeValue::Int(value.get())
    }
}

/// A known `Str`'s text; see `From<Int>`.
impl From<Str> for AttributeValue {
    fn from(text: Str) -> AttributeValue {
        AttributeValue::String(Cow::Owned(text.to_string()))
    }
}

impl From<&Str> for AttributeValue {
    fn from(text: &Str) -> AttributeValue {
        AttributeValue::String(Cow::Owned(text.to_string()))
    }
}

/// A span's attributes, or a span event's or a link's, in the order they
/// were first set. See [`Recorder`'s example](crate::telemetry::Recorder#examples).
pub type Attributes = Vec<(AttributeKey, AttributeValue)>;

/// A metric update's attributes: upstream's `Telemetry.record` takes
/// `domain.*` keys with string values.
/// See [`Recorder`'s example](crate::telemetry::Recorder#examples).
pub type MetricAttributes = Vec<(DomainAttribute, Cow<'static, str>)>;
