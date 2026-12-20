use super::{
    AttributeKey, AttributeValue, Attributes, Counter, DomainAttribute, Histogram, Link, Meter,
    MetricAttributes, SpanContext, SpanExit, SpanId, SpanKind, SpanName, SpanStart, TraceId,
    Tracer,
};
use crate::Timestamp;
use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

/// A [`Tracer`] and a [`Meter`] that keep everything in memory: every span
/// in the order it started, every counter and every histogram observation.
/// Cheap to clone, and every clone shares what it recorded, so a test keeps
/// one and gives the story another.
///
/// # Examples
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::telemetry::{AttributeValue, Counter, Decider, DomainAttribute};
/// # use alchemy_domain_test::telemetry::{Histogram, Link, NotOne, RecordedSpan, Recorder};
/// # use alchemy_domain_test::telemetry::{SpanContext, SpanEvent, SpanExit, SpanKind, SpanName};
/// # use alchemy_domain_test::telemetry::SpanStatus;
/// # use bank_domain::*;
/// #[story]
/// fn main() -> Result<(), Box<dyn std::error::Error>> {
///     let recorder = Recorder::new();
///     let a1 = Account::at("a-1");
///     Story::new()
///         .given(&a1, [AccountEvent::AccountOpened { customer_id: "sam", owner: "sam", tax_id: "tax-sam" }])
///         .provide(CurrentActor::Customer("sam"))
///         .when(DepositMoney { account_id: "a-1", amount: 100 })
///         .then(&a1, [AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }])
///         .when(DepositMoney { account_id: "a-1", amount: 20_000 })
///         .rejected(DepositRejection::TooLarge { max: 10_000 })
///         .check_on(&InMemory::new(bank()?).telemetry(recorder.clone()));
///
///     // Each deposit was decided in a span of its own.
///     let decided = SpanName::decide::<Account, DepositMoney>();
///     let twice: NotOne = recorder.one(&decided).unwrap_err();
///     assert_eq!(twice.found, 2);
///     let [accepted, refused]: [RecordedSpan; 2] = recorder.named(&decided).try_into().unwrap();
///     let decide = Decider::Aggregate { aggregate: "Account".into(), command: "DepositMoney".into() };
///     assert_eq!((&accepted.name, accepted.kind), (&SpanName::Decide(decide), SpanKind::Server));
///     // It continues the span of the send, in its trace, and records the event it committed.
///     let sent: &SpanContext = accepted.parent.as_ref().expect("the send's span");
///     assert_eq!((recorder.span(sent).map(|send| send.kind), &sent.trace_id),
///         (Some(SpanKind::Client), &accepted.context.trace_id));
///     assert!(matches!(&accepted.events[..], [SpanEvent { name, .. }] if name == "MoneyDeposited"));
///     // A rejection is an outcome: its span ends as any other, and says which.
///     assert!(matches!(refused.status, SpanStatus::Ended { exit: SpanExit::Success, .. }));
///     let outcome = refused.attribute(DomainAttribute::Outcome);
///     assert_eq!(outcome, Some(&AttributeValue::from("TooLarge")));
///     // A projection is not part of the trace whose events it takes: it links to it.
///     let ledger = recorder.one(SpanName::projection::<Ledger>())?;
///     assert!(matches!(&ledger.links[..], [Link { context, .. }] if *context == accepted.context));
///
///     let deposits = [(DomainAttribute::Aggregate, "Account"), (DomainAttribute::Command, "DepositMoney")];
///     let too_large = [deposits[0], deposits[1], (DomainAttribute::Outcome, "TooLarge")];
///     assert_eq!(recorder.counter(Counter::Commands, &too_large), 1);
///     // A story's clock stands still while a command is decided.
///     assert_eq!(recorder.histogram(Histogram::CommandDuration, &deposits), [0, 0]);
///     Ok(())
/// }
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
/// See [`Recorder`'s example](crate::telemetry::Recorder#examples).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct RecordedSpan {
    /// What it stands for, as upstream names it: `Domain.decide Wallet.Debit`.
    pub name: SpanName,
    /// Its identity: the trace it is in, and its own id there.
    pub context: SpanContext,
    /// The span it continues, `None` for a root.
    pub parent: Option<SpanContext>,
    /// Its OpenTelemetry kind: client, server, consumer, ...
    pub kind: SpanKind,
    /// When it started, on the run's clock.
    pub start: Timestamp,
    /// In the order each key was first set.
    pub attributes: Attributes,
    /// What it recorded while open: each committed event, by its tag.
    pub events: Vec<SpanEvent>,
    /// The spans it links to without continuing them.
    pub links: Vec<Link>,
    /// Whether it is still open, or when and how it ended.
    pub status: SpanStatus,
}

impl RecordedSpan {
    /// The value of one attribute: a `DomainAttribute`, or a handler's key.
    #[must_use]
    pub fn attribute(&self, key: impl Into<AttributeKey>) -> Option<&AttributeValue> {
        let key = key.into();
        self.attributes.iter().find(|(set, _)| *set == key).map(|(_, value)| value)
    }

    /// Whether it ended (however).
    #[must_use]
    pub fn ended(&self) -> bool {
        matches!(self.status, SpanStatus::Ended { .. })
    }
}

/// An event a span recorded: a committed event, by its tag.
/// See [`Recorder`'s example](crate::telemetry::Recorder#examples).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct SpanEvent {
    /// The committed event's tag.
    pub name: String,
    /// When it was recorded, on the run's clock.
    pub at: Timestamp,
    /// What it is annotated with: the event's `domain.seq`.
    pub attributes: Attributes,
}

/// Whether a span is still open, or how it ended.
/// See [`Recorder`'s example](crate::telemetry::Recorder#examples).
#[derive(Clone, Debug, PartialEq)]
pub enum SpanStatus {
    /// The span has not ended yet.
    Open,
    /// The span ended.
    Ended {
        /// When it ended, on the run's clock.
        at: Timestamp,
        /// How: a success, a declared failure, a defect, or interrupted.
        exit: SpanExit,
    },
}

/// Not exactly one span of a name.
/// See [`Recorder`'s example](crate::telemetry::Recorder#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct NotOne {
    /// The span name asked for: `Domain.decide Wallet.Debit`.
    pub name: SpanName,
    /// How many spans had the name.
    pub found: usize,
    /// The names of every span recorded.
    pub recorded: Vec<SpanName>,
}

impl fmt::Display for NotOne {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "expected one span named {}, found {}; recorded: [", self.name, self.found)?;
        for (i, name) in self.recorded.iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            write!(f, "{name}")?;
        }
        f.write_str("]")
    }
}

impl std::error::Error for NotOne {}

impl Recorder {
    /// A recorder that has recorded nothing yet.
    #[must_use]
    pub fn new() -> Recorder {
        Recorder::default()
    }

    /// Every span, in the order they started.
    #[must_use]
    pub fn spans(&self) -> Vec<RecordedSpan> {
        self.0.borrow().spans.clone()
    }

    /// Every span named `name` (such as [`SpanName::decide`]),
    /// in the order they started.
    #[must_use]
    pub fn named(&self, name: impl std::borrow::Borrow<SpanName>) -> Vec<RecordedSpan> {
        let name = name.borrow();
        self.0.borrow().spans.iter().filter(|span| span.name == *name).cloned().collect()
    }

    /// The one span named `name`.
    ///
    /// # Errors
    /// None or several have it: [`NotOne`] says how many, and what was recorded.
    pub fn one(&self, name: impl std::borrow::Borrow<SpanName>) -> Result<RecordedSpan, NotOne> {
        let name = name.borrow();
        let recording = self.0.borrow();
        let mut first = None;
        let mut found = 0usize;
        for span in &recording.spans {
            if span.name == *name {
                if found == 0 {
                    first = Some(span);
                }
                found += 1;
            }
        }
        if found == 1
            && let Some(span) = first
        {
            return Ok(span.clone());
        }
        Err(NotOne {
            name: name.clone(),
            found,
            recorded: recording.spans.iter().map(|span| span.name.clone()).collect(),
        })
    }

    /// The span a context names, if this recorder started it.
    #[must_use]
    pub fn span(&self, context: &SpanContext) -> Option<RecordedSpan> {
        self.0.borrow().spans.iter().find(|span| span.context == *context).cloned()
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

    fn open(&self, span: &SpanContext, change: impl FnOnce(&mut RecordedSpan)) {
        let mut recording = self.0.borrow_mut();
        if let Some(found) =
            recording.spans.iter_mut().find(|found| found.context == *span && !found.ended())
        {
            change(found);
        }
    }
}

fn same(set: &MetricAttributes, attributes: &[(DomainAttribute, &str)]) -> bool {
    set.len() == attributes.len()
        && attributes
            .iter()
            .all(|(key, value)| set.iter().any(|(k, v)| k == key && v.as_ref() == *value))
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
            found.events.push(SpanEvent { name: name.to_string(), at, attributes });
        });
    }

    fn end(&self, span: &SpanContext, at: Timestamp, exit: SpanExit) {
        self.open(span, |found| found.status = SpanStatus::Ended { at, exit });
    }
}

fn set(attributes: &mut Attributes, key: AttributeKey, value: AttributeValue) {
    match attributes.iter_mut().find(|(set, _)| *set == key) {
        Some((_, old)) => *old = value,
        None => attributes.push((key, value)),
    }
}

impl Meter for Recorder {
    fn add(&self, counter: Counter, value: u64, attributes: MetricAttributes) {
        self.0.borrow_mut().counters.push((counter, attributes, value));
    }

    fn record(&self, histogram: Histogram, value: u64, attributes: MetricAttributes) {
        self.0.borrow_mut().histograms.push((histogram, attributes, value));
    }
}
