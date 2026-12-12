//! What a span and a metric are annotated with: keys (the runtime's own
//! `domain.*` ones, or a handler's) and values.

use crate::symbolic::{Int, Str};
use std::fmt;
use std::hash::{Hash, Hasher};

/// The keys the runtime annotates spans and metrics with: upstream's
/// `domain.*` attributes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DomainAttribute {
    Aggregate,
    Batch,
    Command,
    CommandId,
    Consumer,
    CorrelationId,
    CorrelationIds,
    Decision,
    Event,
    Events,
    Id,
    Key,
    Kind,
    Mode,
    Operation,
    Outcome,
    Policy,
    Projection,
    Query,
    QueryRows,
    Read,
    RewriteId,
    Saga,
    Seq,
    Source,
    Stream,
    System,
    Version,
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
#[derive(Clone, Debug)]
pub enum AttributeKey {
    Domain(DomainAttribute),
    Annotation(String),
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
        AttributeKey::Annotation(key.to_string())
    }
}

impl From<String> for AttributeKey {
    fn from(key: String) -> AttributeKey {
        AttributeKey::Annotation(key)
    }
}

/// A span attribute's value, as OpenTelemetry's are: a string, an integer, a
/// float, a boolean, or a list of strings (`domain.correlation_ids`).
#[derive(Clone, Debug, PartialEq)]
pub enum AttributeValue {
    String(String),
    Int(i64),
    Float(f64),
    Bool(bool),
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
        AttributeValue::String(text.to_string())
    }
}

impl From<String> for AttributeValue {
    fn from(text: String) -> AttributeValue {
        AttributeValue::String(text)
    }
}

impl From<&String> for AttributeValue {
    fn from(text: &String) -> AttributeValue {
        AttributeValue::String(text.clone())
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
        AttributeValue::String(text.to_string())
    }
}

impl From<&Str> for AttributeValue {
    fn from(text: &Str) -> AttributeValue {
        AttributeValue::String(text.to_string())
    }
}

/// A span's attributes, or a span event's or a link's, in the order they
/// were first set.
pub type Attributes = Vec<(AttributeKey, AttributeValue)>;

/// A metric update's attributes: upstream's `Telemetry.record` takes
/// `domain.*` keys with string values.
pub type MetricAttributes = Vec<(DomainAttribute, String)>;
