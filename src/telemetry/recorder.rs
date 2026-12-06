//! A tracer and a meter in memory, for a test to assert what a story
//! recorded: [`Recorder`].

use super::{
    AttributeKey, AttributeValue, Attributes, Counter, DomainAttribute, Histogram, Link, Meter,
    MetricAttributes, SpanContext, SpanExit, SpanId, SpanKind, SpanName, SpanStart, TraceId,
    Tracer,
};
use crate::time::Timestamp;
use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

/// A [`Tracer`] and a [`Meter`] that keep everything in memory: every span
/// in the order it started, every counter and every histogram observation.
/// Cheap to clone, and every clone shares what it recorded, so a test keeps
/// one and gives the story another:
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::telemetry::{Counter, DomainAttribute, Recorder};
/// # use bank_domain::*;
/// let recorder = Recorder::new();
/// Story::new(bank())
///     .telemetry(recorder.clone())
///     .scenario()
///     .when(DepositMoney { account_id: "a-1".into(), amount: 20_000.into() })
///     .rejected(DepositRejection::TooLarge { max: 10_000.into() })
///     .check();
///
/// let decide = recorder.one("Domain.decide Account.DepositMoney").unwrap();
/// assert_eq!(
///     decide.attribute(DomainAttribute::Outcome),
///     Some(&"TooLarge".into()),
/// );
/// let refused = [
///     (DomainAttribute::Aggregate, "Account"),
///     (DomainAttribute::Command, "DepositMoney"),
///     (DomainAttribute::Outcome, "TooLarge"),
/// ];
/// assert_eq!(recorder.counter(Counter::Commands, &refused), 1);
/// ```
///
/// Its ids count up from 1, rendered in hex at OpenTelemetry's widths (32
/// digits for a trace, 16 for a span), so a test that runs the same story
/// twice sees the same ids.
#[derive(Clone, Debug, Default)]
pub struct Recorder(Rc<RefCell<Recording>>);

#[derive(Debug, Default)]
struct Recording {
    spans: Vec<RecordedSpan>,
    traces: u64,
    counters: Vec<(Counter, MetricAttributes, u64)>,
    histograms: Vec<(Histogram, MetricAttributes, u64)>,
}

/// A span as a [`Recorder`] holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordedSpan {
    pub name: SpanName,
    pub context: SpanContext,
    /// The span it continues, `None` for a root.
    pub parent: Option<SpanContext>,
    pub kind: SpanKind,
    pub start: Timestamp,
    /// In the order each key was first set.
    pub attributes: Attributes,
    pub events: Vec<SpanEvent>,
    pub links: Vec<Link>,
    pub status: SpanStatus,
}

impl RecordedSpan {
    /// The value of one attribute: a `DomainAttribute`, or a handler's key.
    #[must_use]
    pub fn attribute(&self, key: impl Into<AttributeKey>) -> Option<&AttributeValue> {
        let key = key.into();
        self.attributes
            .iter()
            .find(|(set, _)| *set == key)
            .map(|(_, value)| value)
    }

    /// Whether it ended (however).
    #[must_use]
    pub fn ended(&self) -> bool {
        matches!(self.status, SpanStatus::Ended { .. })
    }
}

/// An event a span recorded: a committed event, by its tag.
#[derive(Clone, Debug, PartialEq)]
pub struct SpanEvent {
    pub name: String,
    pub at: Timestamp,
    pub attributes: Attributes,
}

/// Whether a span is still open, or how it ended.
#[derive(Clone, Debug, PartialEq)]
pub enum SpanStatus {
    Open,
    Ended { at: Timestamp, exit: SpanExit },
}

/// Not exactly one span of a name: the name asked for and the names of the
/// spans found under it, or of every span when none was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotOne {
    pub name: String,
    /// How many spans had the name.
    pub found: usize,
    /// The names of every span recorded.
    pub recorded: Vec<String>,
}

impl fmt::Display for NotOne {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "expected one span named {}, found {}; recorded: [{}]",
            self.name,
            self.found,
            self.recorded.join(", ")
        )
    }
}

impl std::error::Error for NotOne {}

impl Recorder {
    #[must_use]
    pub fn new() -> Recorder {
        Recorder::default()
    }

    /// Every span, in the order they started.
    #[must_use]
    pub fn spans(&self) -> Vec<RecordedSpan> {
        self.0.borrow().spans.clone()
    }

    /// Every span whose name reads `name` (`Domain.decide Wallet.Debit`),
    /// in the order they started.
    #[must_use]
    pub fn named(&self, name: &str) -> Vec<RecordedSpan> {
        let Some(name) = SpanName::parse(name) else {
            return Vec::new();
        };
        self.0
            .borrow()
            .spans
            .iter()
            .filter(|span| span.name == name)
            .cloned()
            .collect()
    }

    /// The one span whose name reads `name`.
    ///
    /// # Errors
    /// None or several have it: [`NotOne`] says how many, and what was recorded.
    pub fn one(&self, name: &str) -> Result<RecordedSpan, NotOne> {
        let mut found = self.named(name);
        if found.len() == 1 {
            return Ok(found.remove(0));
        }
        Err(NotOne {
            name: name.to_string(),
            found: found.len(),
            recorded: self
                .0
                .borrow()
                .spans
                .iter()
                .map(|span| span.name.to_string())
                .collect(),
        })
    }

    /// The span a context names, if this recorder started it.
    #[must_use]
    pub fn span(&self, context: &SpanContext) -> Option<RecordedSpan> {
        self.0
            .borrow()
            .spans
            .iter()
            .find(|span| span.context == *context)
            .cloned()
    }

    /// A counter's value for one set of attributes, given in any order: the
    /// sum of every update with exactly those.
    #[must_use]
    pub fn counter(&self, counter: Counter, attributes: &[(DomainAttribute, &str)]) -> u64 {
        self.0
            .borrow()
            .counters
            .iter()
            .filter(|(of, set, _)| *of == counter && same(set, attributes))
            .map(|(_, _, value)| value)
            .sum()
    }

    /// A histogram's observations for one set of attributes, given in any
    /// order, in the order they were recorded.
    #[must_use]
    pub fn histogram(
        &self,
        histogram: Histogram,
        attributes: &[(DomainAttribute, &str)],
    ) -> Vec<u64> {
        self.0
            .borrow()
            .histograms
            .iter()
            .filter(|(of, set, _)| *of == histogram && same(set, attributes))
            .map(|(_, _, value)| *value)
            .collect()
    }

    /// Every counter update, in order: the counter, its attributes and the
    /// value added.
    #[must_use]
    pub fn counters(&self) -> Vec<(Counter, MetricAttributes, u64)> {
        self.0.borrow().counters.clone()
    }

    /// Every histogram observation, in order.
    #[must_use]
    pub fn histograms(&self) -> Vec<(Histogram, MetricAttributes, u64)> {
        self.0.borrow().histograms.clone()
    }

    /// Apply a change to the open span `span` names.
    fn open(&self, span: &SpanContext, change: impl FnOnce(&mut RecordedSpan)) {
        let mut recording = self.0.borrow_mut();
        if let Some(found) = recording
            .spans
            .iter_mut()
            .find(|found| found.context == *span && !found.ended())
        {
            change(found);
        }
    }
}

/// Whether a metric update's attributes are exactly these, in any order.
fn same(set: &MetricAttributes, attributes: &[(DomainAttribute, &str)]) -> bool {
    set.len() == attributes.len()
        && attributes
            .iter()
            .all(|(key, value)| set.iter().any(|(k, v)| k == key && v == value))
}

impl Tracer for Recorder {
    fn start(&self, start: SpanStart) -> Option<SpanContext> {
        let mut recording = self.0.borrow_mut();
        // A child is in its parent's trace; a root starts the next one.
        let trace_id = if let Some(parent) = &start.parent {
            parent.trace_id.clone()
        } else {
            recording.traces += 1;
            TraceId::new(format!("{:032x}", recording.traces))
        };
        let context = SpanContext {
            trace_id,
            span_id: SpanId::new(format!("{:016x}", recording.spans.len() + 1)),
            sampled: true,
        };
        let mut attributes = Attributes::new();
        for (key, value) in start.attributes {
            set(&mut attributes, key, value);
        }
        recording.spans.push(RecordedSpan {
            name: start.name,
            context: context.clone(),
            parent: start.parent,
            kind: start.kind,
            start: start.at,
            attributes,
            events: Vec::new(),
            links: start.links,
            status: SpanStatus::Open,
        });
        Some(context)
    }

    fn attribute(&self, span: &SpanContext, key: AttributeKey, value: AttributeValue) {
        self.open(span, |found| set(&mut found.attributes, key, value));
    }

    fn event(&self, span: &SpanContext, name: &str, at: Timestamp, attributes: Attributes) {
        self.open(span, |found| {
            found.events.push(SpanEvent {
                name: name.to_string(),
                at,
                attributes,
            });
        });
    }

    fn end(&self, span: &SpanContext, at: Timestamp, exit: SpanExit) {
        self.open(span, |found| found.status = SpanStatus::Ended { at, exit });
    }
}

/// Set an attribute: in its place when its key is set already, as a map keeps it.
fn set(attributes: &mut Attributes, key: AttributeKey, value: AttributeValue) {
    match attributes.iter_mut().find(|(set, _)| *set == key) {
        Some((_, old)) => *old = value,
        None => attributes.push((key, value)),
    }
}

impl Meter for Recorder {
    fn add(&self, counter: Counter, value: u64, attributes: MetricAttributes) {
        self.0
            .borrow_mut()
            .counters
            .push((counter, attributes, value));
    }

    fn record(&self, histogram: Histogram, value: u64, attributes: MetricAttributes) {
        self.0
            .borrow_mut()
            .histograms
            .push((histogram, attributes, value));
    }
}
