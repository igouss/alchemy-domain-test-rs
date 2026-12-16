//! A story's steps, as a story records them: one [`Step`] per step.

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
use crate::runtime::RunStatus;
use crate::time::ClockAt;
use crate::verify::RuleId;
use std::any::Any;
use std::fmt;
use std::rc::Rc;

use super::report::Compared;
use super::{Dialect, ExpectedEvents, ProbeCheck, StepKind};

pub(super) use calls::{Among, Ending, Op, named, shown};
pub use commands::Sent;
pub(super) use commands::{CommitGiven, shown_events};
pub(crate) use commands::{Outcome, Sending};
pub(crate) use reads::Check;
pub(super) use reads::{
    CheckEmitted, CheckEntries, CheckResources, Checking, Pattern, Unshared, Unstreamed,
};
pub(crate) use reads::{ClientRead, Expecting, QueryExpect, QueryStep, ReadExpect, ReadStep};
pub use revisions::Quietly;
pub(super) use revisions::{Revise, Revising, Unrevised};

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
    pub(super) stream: StreamRef,
    pub(super) key: Key,
}

impl StreamId {
    pub(super) fn of<A: Aggregate>(instance: &Ref<A>) -> StreamId {
        StreamId { stream: instance.stream(), key: Key::of::<A>() }
    }
    pub(super) fn aggregate(&self) -> &Name {
        self.stream.origin().name()
    }
}

/// How a `saga` step's expectation fails: what it expected, and where the run is.
pub(super) type SagaCheck = Rc<dyn Fn(Option<&RunStatus>) -> Result<(), Compared>>;

/// A step's text that depends on how the dialect writes values.
pub(crate) type Shown = Rc<dyn Fn(&dyn Dialect) -> String>;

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

#[derive(Clone)]
pub(crate) enum Step {
    Given {
        stream: StreamId,
        /// The events, on one line.
        shown: Shown,
        commit: Rc<CommitGiven>,
    },
    When {
        command: Sending,
        /// The id it is sent under: one the story names, or `story:<step>`.
        command_id: Option<String>,
        /// What a typed story's `when` takes of what the story carries, beside
        /// what was provided so far; none in a dynamic story.
        carried: Option<Carried>,
    },
    Then {
        stream: StreamId,
        events: Rc<ExpectedEvents>,
    },
    Rejected {
        rejection: Val,
    },
    Replied {
        reply: Val,
    },
    State {
        stream: StreamId,
        check: Check,
    },
    View {
        view: Key,
        key: String,
        check: Option<Check>,
    },
    Emitted {
        view: Key,
        key: String,
        /// The expected events, on one line; none for a check.
        shown: Option<Shown>,
        check: Rc<CheckEmitted>,
    },
    Streamed {
        stream: StreamSpec,
        key: String,
        /// The expected entries, on one line.
        shown: Shown,
        check: Rc<CheckEntries>,
    },
    Query(Rc<QueryStep>),
    /// A client's read of a view or a stream, judged by its validator.
    Read(Rc<ReadStep>),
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
    Clock {
        at: ClockAt,
    },
    Advance {
        by: Advance,
    },
    Shred {
        subject: String,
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
    /// A rewrite or a compaction of one instance.
    Revise {
        kind: Revising,
        stream: StreamId,
        /// The rewrite, or the compaction's name, on one line.
        shown: Shown,
        run: Rc<Revise>,
        /// The `then`s after it see nothing of it (upstream's `quietly`).
        quietly: bool,
    },
    /// A check of what the system holds, named, that reads it through a probe.
    Holds {
        name: Name,
        check: ProbeCheck,
    },
    /// A rule of the model, held all along up to the step.
    HoldsRule {
        rule: RuleId,
    },
    /// A value the run's handlers share (a store), held against a check.
    Resource {
        resource: Name,
        check: Rc<CheckResources>,
    },
    /// What a story carries, or a service it provides, from here on.
    Carry {
        /// The carrier, or the service's name.
        carrier: Name,
        carries: Rc<dyn Carries>,
    },
}

/// What a `provide` step gives every step after it: a typed story's carrier, or a service the
/// binding provides by its name.
pub(crate) trait Carries {
    /// Whether each `when` computes what it gives: a step only the model in memory runs.
    fn computed(&self) -> bool;
    /// From here on: what is provided, and what each `when` computes.
    fn carry(&self, provided: &mut Services, computed: &mut Vec<(Key, Provider)>);
    /// The value, as the story writes it; none for a step that is not code.
    fn shown(&self) -> Option<&str>;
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

impl Carried {
    pub(crate) fn at(&self, sent: &Sent<'_>) -> Result<Services, NotProvided> {
        match self {
            Carried::Value(contexts) => Ok(contexts.clone()),
            Carried::Computed(make) => make(sent),
        }
    }
}

impl Step {
    pub(crate) fn kind(&self) -> StepKind {
        match self {
            Step::Given { .. } => StepKind::Given,
            Step::When { .. } => StepKind::When,
            Step::Then { .. } => StepKind::Then,
            Step::Rejected { .. } => StepKind::Rejected,
            Step::Replied { .. } => StepKind::Replied,
            Step::State { .. } => StepKind::State,
            Step::View { .. } => StepKind::View,
            Step::Emitted { .. } => StepKind::Emitted,
            Step::Streamed { .. } => StepKind::Streamed,
            Step::Query { .. } => StepKind::Query,
            Step::Read(_) => StepKind::Read,
            Step::Call { .. } => StepKind::Call,
            Step::Answer { .. } => StepKind::Answer,
            Step::Returned { .. } => StepKind::Returned,
            Step::Clock { .. } => StepKind::Clock,
            Step::Advance { .. } => StepKind::Advance,
            Step::Shred { .. } => StepKind::Shred,
            Step::Start { .. } => StepKind::Start,
            Step::Signal { .. } => StepKind::Signal,
            Step::Saga { .. } => StepKind::Saga,
            Step::Revise { kind, .. } => match kind {
                Revising::Rewrite => StepKind::Rewrite,
                Revising::Compact => StepKind::Compact,
            },
            Step::Carry { .. } => StepKind::Provide,
            Step::Resource { .. } => StepKind::Resource,
            Step::Holds { .. } | Step::HoldsRule { .. } => StepKind::Holds,
        }
    }

    /// Whether it looks inside the model (its history, events, states,
    /// views, calls, sagas, command ids): a step only the model in memory runs.
    pub(crate) fn looks_inside(&self) -> bool {
        if let Step::Carry { carries, .. } = self {
            return carries.computed();
        }
        !matches!(
            self,
            Step::When { command_id: None, carried: None | Some(Carried::Value(_)), .. }
                | Step::Rejected { .. }
                | Step::Replied { .. }
                | Step::Query(_)
                | Step::Clock { .. }
                | Step::Advance { .. }
                | Step::Holds { .. }
        )
    }

    /// A one-line summary of the step, before it runs.
    pub(crate) fn describe(&self, dialect: &dyn Dialect) -> String {
        let brief = |value: &Val| summarize(dialect, value);
        let checked = |check: &Check| check.described(dialect);
        match self {
            Step::Given { stream, shown, .. } | Step::Revise { stream, shown, .. } => {
                format!("{}: {}", stream.stream, shown(dialect))
            }
            Step::When { command, .. } => brief(&command.command),
            Step::Then { stream, events } => {
                format!("{}: {}", stream.stream, shown_events(dialect, events))
            }
            Step::Rejected { rejection } => brief(rejection),
            Step::Replied { reply } => brief(reply),
            Step::State { stream, check } => format!("{}{}", stream.stream, checked(check)),
            Step::View { view, key, check } => match check {
                Some(check) => format!("{view}({key}){}", checked(check)),
                None => format!("{view}({key}): none"),
            },
            Step::Emitted { view, key, shown, .. } => match shown {
                Some(shown) => format!("{view}({key}): {}", shown(dialect)),
                None => format!("{view}({key})"),
            },
            Step::Streamed { stream, key, shown, .. } => {
                format!("{}/{key}: {}", stream.name, shown(dialect))
            }
            Step::Read(step) => match &step.expect {
                ReadExpect::Reads(check) => {
                    format!("{}({}){}", step.read.of(), step.key, checked(check))
                }
                ReadExpect::Nothing => format!("{}({}): none", step.read.of(), step.key),
                ReadExpect::Rejection => format!("{}({})", step.read.of(), step.key),
            },
            Step::Query(step) => match &step.shown {
                Some(shown) => format!("{} {}: {}", step.query, brief(&step.input), shown(dialect)),
                None => format!("{} {}", step.query, brief(&step.input)),
            },
            Step::Call { op, .. } => op.call_name(),
            Step::Answer { op, answer } => match answer {
                Exit::Success(value) => format!("{} → {}", op.call_name(), brief(value)),
                Exit::Failure(error) => format!("{} → fail {}", op.call_name(), brief(error)),
                Exit::Die(_) => format!("{} → die", op.call_name()),
            },
            Step::Returned { op, expected } => match expected {
                Ending::Returned(value) => format!("{} → {}", op.call_name(), brief(value)),
                Ending::Failed(error) => format!("{} → failed {}", op.call_name(), brief(error)),
                Ending::Died => format!("{} → died", op.call_name()),
            },
            Step::Clock { at } => at.describe(),
            Step::Advance { by } => by.describe(),
            Step::Shred { subject } => subject.clone(),
            Step::Start { saga, key, .. } => format!("{saga} {key:?}"),
            Step::Signal { saga, key, signal, value } => {
                format!("{saga} {key:?}: {signal} = {}", brief(value))
            }
            Step::Saga { saga, key, status, .. } => format!("{saga} {key:?}: {status}"),
            Step::Carry { carrier, carries } if carries.computed() => {
                format!("{carrier} = (computed at each when)")
            }
            Step::Carry { carrier, .. } => carrier.to_string(),
            Step::Resource { resource, .. } => resource.to_string(),
            Step::Holds { name, .. } => name.to_string(),
            Step::HoldsRule { rule } => rule.to_string(),
        }
    }
}
