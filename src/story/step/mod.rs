//! A story's steps, as a story records them: one [`Step`] per step, split into
//! client-visible steps ([`ClientStep`]) and white-box model steps ([`ModelStep`]).

mod calls;
mod commands;
mod reads;
mod revisions;

use crate::Aggregate;
use crate::Exit;
use crate::aggregate::Ref;
use crate::block::{Name, StreamRef};
use crate::dynamic::{Advance, Key, StreamSpec, Val};
use crate::model::Services;
use crate::runtime::SagaEntry;
use crate::time::ClockAt;
use crate::verify::RuleId;
use std::any::Any;
use std::fmt;
use std::rc::Rc;

use super::report::Compared;
use super::{Dialect, ExpectedEvents, ProbeCheck, StepKind};

pub(super) use calls::{Among, Ending, Op, named, shown};
pub use commands::Sent;
pub(super) use commands::shown_events;
pub(crate) use commands::{Outcome, Sending};
#[cfg(feature = "wasm")]
pub(super) use reads::Matcher;
pub(crate) use reads::{
    Check, ClientRead, EmittedExpect, QueryExpect, QueryStep, ReadExpect, ReadStep, ViewExpect,
    rows_extract,
};
pub(super) use reads::{CheckResources, Checking, Pattern, Unshared, Unstreamed, briefs, listed};
pub use revisions::Quietly;
pub(super) use revisions::{Revision, Unrevised};

pub(crate) fn summarize(dialect: &dyn Dialect, value: &Val) -> String {
    clip(&dialect.brief(value), 80)
}

pub(in crate::story) fn summarize_all<'v>(
    dialect: &dyn Dialect,
    values: impl IntoIterator<Item = &'v Val>,
    none: &str,
) -> String {
    let briefs: Vec<String> = values.into_iter().map(|value| dialect.brief(value)).collect();
    one_line(&briefs, none)
}

pub(in crate::story) fn joined<'a>(items: &'a [String], sep: &'a str) -> impl fmt::Display + 'a {
    fmt::from_fn(move |f| {
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                f.write_str(sep)?;
            }
            f.write_str(item)?;
        }
        Ok(())
    })
}

pub(in crate::story) fn clipped_joined<'a>(
    items: &'a [String],
    sep: &'a str,
    max: usize,
) -> impl fmt::Display + 'a {
    fmt::from_fn(move |f| {
        let total = items.iter().map(|s| s.chars().count()).sum::<usize>()
            + sep.chars().count() * items.len().saturating_sub(1);
        if total <= max {
            return write!(f, "{}", joined(items, sep));
        }
        let chars = items
            .iter()
            .enumerate()
            .flat_map(|(i, s)| (i > 0).then_some(sep).into_iter().chain([s.as_str()]))
            .flat_map(str::chars);
        for ch in chars.take(max.saturating_sub(1)) {
            write!(f, "{ch}")?;
        }
        f.write_str("…")
    })
}

pub(in crate::story) fn one_line(items: &[String], none: &str) -> String {
    if items.is_empty() { none.to_string() } else { format!("{}", clipped_joined(items, ", ", 80)) }
}

pub(in crate::story) fn clip(text: &str, max: usize) -> String {
    if text.chars().count() > max {
        let mut out: String = text.chars().take(max - 1).collect();
        out.push('…');
        out
    } else {
        text.to_string()
    }
}

#[derive(Clone)]
pub(crate) struct StreamId {
    pub(crate) stream: StreamRef,
    pub(crate) key: Key,
}

impl StreamId {
    pub(crate) fn of<A: Aggregate>(instance: &Ref<A>) -> StreamId {
        StreamId { stream: instance.stream(), key: Key::of::<A>() }
    }
    pub(super) fn aggregate(&self) -> &Name {
        self.stream.origin().name()
    }
}

/// How a `saga` step's expectation fails: what it expected, and where the run is.
pub(super) type SagaCheck = Rc<dyn Fn(Option<&SagaEntry>) -> Result<(), Compared>>;

pub(super) type Provider = Computes<Rc<dyn Any>>;

/// What computes a value from the command about to be sent, or says why it could not.
pub(crate) type Computes<T> = Rc<dyn Fn(&Sent<'_>) -> Result<T, NotProvided>>;

/// Why a service computed for a `when` was not: the service, and what computing it failed with.
pub(crate) struct NotProvided {
    service: Name,
    why: Box<dyn fmt::Display>,
}

impl NotProvided {
    pub(crate) fn new(service: Name, why: impl fmt::Display + 'static) -> NotProvided {
        NotProvided { service, why: Box::new(why) }
    }
}

impl fmt::Display for NotProvided {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} could not be provided: {}", self.service, self.why)
    }
}

/// A story step: either a client-visible step that runs on any driver, or a white-box step that
/// looks inside the in-memory model.
#[derive(Clone)]
pub(crate) enum Step {
    Client(ClientStep),
    Model(ModelStep),
}

/// Steps visible to a client of the system: runnable on any [`Driver`](crate::driver::Driver).
#[derive(Clone)]
pub(crate) enum ClientStep {
    When {
        command: Sending,
        /// What a typed story's `when` takes of what the story carries, beside
        /// what was provided so far; none in a dynamic story.
        carried: Option<Services>,
    },
    Replied {
        reply: Val,
    },
    Rejected {
        rejection: Val,
    },
    Query(Rc<QueryStep>),
    /// Static services provided from here on.
    Carry {
        carrier: Name,
        carry: StaticCarry,
    },
    Clock {
        at: ClockAt,
    },
    Advance {
        by: Advance,
    },
    /// A check of what the system holds, named, that reads it through a probe.
    Holds {
        name: Name,
        check: ProbeCheck,
    },
}

/// Steps that look inside the model: runnable only on [`InMemory`](crate::InMemory).
#[derive(Clone)]
pub(crate) enum ModelStep {
    Given {
        stream: StreamId,
        events: Vec<Val>,
    },
    /// A `when` sent under an explicit command id.
    WhenAs {
        command: Sending,
        command_id: String,
        carried: Option<Carried>,
    },
    /// A typed `when` whose carried request contexts are computed per command.
    WhenComputed {
        command: Sending,
        carried: Computes<Services>,
    },
    /// A `when` or `when_as` whose committed events are skipped for streams with no prior unasserted events.
    WhenQuiet {
        command: Sending,
        command_id: Option<String>,
        carried: Option<Carried>,
    },
    /// A `clock` step whose triggered events are skipped for streams with no prior unasserted events.
    ClockQuiet {
        at: ClockAt,
    },
    /// An `advance` step whose triggered events are skipped for streams with no prior unasserted events.
    AdvanceQuiet {
        by: Advance,
    },
    /// Computed services provided from here on.
    Carry {
        carrier: Name,
        carry: ComputedCarry,
    },
    Then {
        stream: StreamId,
        events: Rc<ExpectedEvents>,
    },
    State {
        stream: StreamId,
        check: Check,
    },
    View {
        view: Key,
        key: String,
        expect: ViewExpect,
    },
    Emitted {
        view: Key,
        key: String,
        expect: EmittedExpect,
    },
    /// A client's read of a view or a stream, judged by its validator.
    Read(Rc<ReadStep>),
    /// A rule of the model, held all along up to the step.
    HoldsRule {
        rule: RuleId,
    },
    Streamed {
        stream: StreamSpec,
        key: String,
        expected: Vec<Check>,
    },
    /// A rewrite or a compaction of one instance.
    Revise {
        stream: StreamId,
        revision: Revision,
        /// The `then`s after it see nothing of it (upstream's `quietly`).
        quietly: bool,
    },
    Shred {
        subject: String,
        reuse: bool,
    },
    Call {
        op: Op,
        /// What the step expects of the call's arguments.
        check: Check,
    },
    Answer {
        op: Op,
        answer: Exit<Val, Val>,
    },
    Returned {
        op: Op,
        expected: Ending,
    },
    Start {
        saga: Key,
        key: String,
        input: Val,
    },
    Signal {
        saga: Key,
        key: String,
        signal: Name,
        value: Val,
    },
    Saga {
        saga: Key,
        key: String,
        /// The expected status, without what it holds.
        status: &'static str,
        check: SagaCheck,
    },
    /// A value the run's handlers share (a store), held against a check.
    Resource {
        resource: Name,
        check: Rc<CheckResources>,
    },
}

/// Static services carried from a `provide` step onwards.
/// `replace_shown: Some(text)` replaces everything carried previously (typed `Story::provide`);
/// `None` overlays `contexts` on top of what was provided before (dynamic `DynStory::provide`).
#[derive(Clone)]
pub(crate) struct StaticCarry {
    pub(crate) contexts: Services,
    pub(crate) replace_shown: Option<String>,
}

/// Computed services carried from a `provide_with` step onwards.
/// `overlay: None` clears previous services (typed `Story::provide_with`);
/// `Some((key, provider))` overlays one computed named service (dynamic `DynStory::provide_with`).
#[derive(Clone)]
pub(crate) struct ComputedCarry {
    pub(crate) overlay: Option<(Key, Provider)>,
}

/// What a typed story's `when` takes of what the story carries: the request
/// contexts its command declares, provided.
#[derive(Clone)]
pub(crate) enum Carried {
    Value(Services),
    /// Computed from the command about to be sent, as `provide_with` says;
    /// or why they could not be.
    Computed(Computes<Services>),
}

pub(crate) fn with_carried(provided: &Services, carried: Option<&Services>) -> Services {
    carried.map_or_else(|| provided.clone(), |carried| provided.clone().overlaid(carried))
}

impl Step {
    pub(crate) fn kind(&self) -> StepKind {
        match self {
            Step::Client(step) => step.kind(),
            Step::Model(step) => step.kind(),
        }
    }

    /// Whether it looks inside the model (its history, events, states,
    /// views, calls, sagas, command ids): a step only the model in memory runs.
    pub(crate) fn looks_inside(&self) -> bool {
        matches!(self, Step::Model(_))
    }

    /// A one-line summary of the step, before it runs.
    pub(crate) fn describe(&self, dialect: &dyn Dialect) -> String {
        match self {
            Step::Client(step) => step.describe(dialect),
            Step::Model(step) => step.describe(dialect),
        }
    }
}

impl ClientStep {
    pub(crate) fn kind(&self) -> StepKind {
        match self {
            ClientStep::When { .. } => StepKind::When,
            ClientStep::Replied { .. } => StepKind::Replied,
            ClientStep::Rejected { .. } => StepKind::Rejected,
            ClientStep::Query(_) => StepKind::Query,
            ClientStep::Carry { .. } => StepKind::Provide,
            ClientStep::Clock { .. } => StepKind::Clock,
            ClientStep::Advance { .. } => StepKind::Advance,
            ClientStep::Holds { .. } => StepKind::Holds,
        }
    }

    pub(crate) fn describe(&self, dialect: &dyn Dialect) -> String {
        let brief = |value: &Val| summarize(dialect, value);
        match self {
            ClientStep::When { command, .. } => brief(&command.command),
            ClientStep::Replied { reply } => brief(reply),
            ClientStep::Rejected { rejection } => brief(rejection),
            ClientStep::Query(step) => match step.expect.shown(dialect) {
                Some(shown) => format!("{} {}: {shown}", step.query, brief(&step.input)),
                None => format!("{} {}", step.query, brief(&step.input)),
            },
            ClientStep::Carry { carrier, .. } => carrier.to_string(),
            ClientStep::Clock { at } => at.describe(),
            ClientStep::Advance { by } => by.describe(),
            ClientStep::Holds { name, .. } => name.to_string(),
        }
    }
}

impl ModelStep {
    pub(crate) fn kind(&self) -> StepKind {
        match self {
            ModelStep::Given { .. } => StepKind::Given,
            ModelStep::WhenAs { .. }
            | ModelStep::WhenComputed { .. }
            | ModelStep::WhenQuiet { .. } => StepKind::When,
            ModelStep::ClockQuiet { .. } => StepKind::Clock,
            ModelStep::AdvanceQuiet { .. } => StepKind::Advance,
            ModelStep::Carry { .. } => StepKind::Provide,
            ModelStep::Then { .. } => StepKind::Then,
            ModelStep::State { .. } => StepKind::State,
            ModelStep::View { .. } => StepKind::View,
            ModelStep::Emitted { .. } => StepKind::Emitted,
            ModelStep::Read(_) => StepKind::Read,
            ModelStep::HoldsRule { .. } => StepKind::Holds,
            ModelStep::Streamed { .. } => StepKind::Streamed,
            ModelStep::Revise { revision, .. } => match revision {
                Revision::Rewrite { .. } => StepKind::Rewrite,
                Revision::Compact { .. } => StepKind::Compact,
            },
            ModelStep::Shred { .. } => StepKind::Shred,
            ModelStep::Call { .. } => StepKind::Call,
            ModelStep::Answer { .. } => StepKind::Answer,
            ModelStep::Returned { .. } => StepKind::Returned,
            ModelStep::Start { .. } => StepKind::Start,
            ModelStep::Signal { .. } => StepKind::Signal,
            ModelStep::Saga { .. } => StepKind::Saga,
            ModelStep::Resource { .. } => StepKind::Resource,
        }
    }

    pub(crate) fn describe(&self, dialect: &dyn Dialect) -> String {
        let brief = |value: &Val| summarize(dialect, value);
        let checked = |check: &Check| check.described(dialect);
        match self {
            ModelStep::Given { stream, events } => {
                format!("{}: {}", stream.stream, summarize_all(dialect, events, "nothing new"))
            }
            ModelStep::WhenAs { command, .. }
            | ModelStep::WhenComputed { command, .. }
            | ModelStep::WhenQuiet { command, .. } => brief(&command.command),
            ModelStep::ClockQuiet { at } => at.describe(),
            ModelStep::AdvanceQuiet { by } => by.describe(),
            ModelStep::Carry { carrier, .. } => format!("{carrier} = (computed at each when)"),
            ModelStep::Then { stream, events } => {
                format!("{}: {}", stream.stream, shown_events(dialect, events))
            }
            ModelStep::State { stream, check } => format!("{}{}", stream.stream, checked(check)),
            ModelStep::View { view, key, expect } => match expect {
                ViewExpect::Exists(check) => format!("{view}({key}){}", checked(check)),
                ViewExpect::Absent => format!("{view}({key}): none"),
            },
            ModelStep::Emitted { view, key, expect } => match expect {
                EmittedExpect::Events(expected) => {
                    format!("{view}({key}): {}", briefs(dialect, expected, "nothing"))
                }
                EmittedExpect::Holds(_) => format!("{view}({key})"),
            },
            ModelStep::Read(step) => match &step.expect {
                ReadExpect::Reads(check) => {
                    format!("{}({}){}", step.read.of(), step.key, checked(check))
                }
                ReadExpect::Nothing => format!("{}({}): none", step.read.of(), step.key),
                ReadExpect::Rejection => format!("{}({})", step.read.of(), step.key),
            },
            ModelStep::HoldsRule { rule } => rule.to_string(),
            ModelStep::Streamed { stream, key, expected } => {
                format!("{}/{key}: {}", stream.name, briefs(dialect, expected, "nothing new"))
            }
            ModelStep::Revise { stream, revision, .. } => match revision {
                Revision::Rewrite { input, .. } => format!("{}: {}", stream.stream, brief(input)),
                Revision::Compact { key } => format!("{}: {key}", stream.stream),
            },
            ModelStep::Shred { subject, .. } => subject.clone(),
            ModelStep::Call { op, .. } => op.call_name(),
            ModelStep::Answer { op, answer } => match answer {
                Exit::Success(value) => format!("{} → {}", op.call_name(), brief(value)),
                Exit::Failure(error) => format!("{} → fail {}", op.call_name(), brief(error)),
                Exit::Die(_) => format!("{} → die", op.call_name()),
            },
            ModelStep::Returned { op, expected } => match expected {
                Ending::Returned(value) => format!("{} → {}", op.call_name(), brief(value)),
                Ending::Failed(error) => format!("{} → failed {}", op.call_name(), brief(error)),
                Ending::Died => format!("{} → died", op.call_name()),
            },
            ModelStep::Start { saga, key, .. } => format!("{saga} {key:?}"),
            ModelStep::Signal { saga, key, signal, value } => {
                format!("{saga} {key:?}: {signal} = {}", brief(value))
            }
            ModelStep::Saga { saga, key, status, .. } => format!("{saga} {key:?}: {status}"),
            ModelStep::Resource { resource, .. } => resource.to_string(),
        }
    }
}
