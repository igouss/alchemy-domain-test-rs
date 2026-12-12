//! A story's steps, as a story records them: one [`Step`] per step, and
//! what the steps of each family hold, in a file per family.

mod calls;
mod commands;
mod reads;
mod revisions;

use crate::aggregate::{Aggregate, Ref};
use crate::block::{Name, StreamRef};
use crate::dynamic::{Advance, Key, ServiceKey, StreamSpec, Val};
use crate::message::Exit;
use crate::model::Services;
use crate::runtime::RunStatus;
use crate::time::ClockAt;
use std::any::Any;
use std::rc::Rc;

use super::{Dialect, ExpectedEvents, ProbeCheck, StepKind};

pub(super) use calls::{Ending, Op, named, shown};
pub use commands::Sent;
pub(super) use commands::{CommitGiven, shown_events};
pub(crate) use commands::{Outcome, Sending};
pub use reads::Check;
pub(super) use reads::{CheckEmitted, CheckEntries, CheckResources, Checking, Expectation};
pub(crate) use reads::{ClientRead, Expecting, QueryExpect, QueryStep, ReadExpect, ReadStep};
pub use revisions::Quietly;
pub(super) use revisions::{Revise, Revising};

/// A value on one line of a report, as the dialect writes it.
pub(crate) fn summarize(dialect: &dyn Dialect, value: &Val) -> String {
    clip(&dialect.brief(value), 80)
}

/// Values on one line of a report, or `none` when there are none.
pub(in crate::story) fn summarize_all<'v>(
    dialect: &dyn Dialect,
    values: impl IntoIterator<Item = &'v Val>,
    none: &str,
) -> String {
    let briefs: Vec<String> = values.into_iter().map(|value| dialect.brief(value)).collect();
    one_line(&briefs, none)
}

/// Items on one line of a report, or `none` when there are none.
pub(in crate::story) fn one_line(items: &[String], none: &str) -> String {
    if items.is_empty() { none.to_string() } else { clip(&items.join(", "), 80) }
}

/// Text cut to `max` characters, the last one an ellipsis.
pub(in crate::story) fn clip(text: &str, max: usize) -> String {
    if text.chars().count() > max {
        let mut out: String = text.chars().take(max - 1).collect();
        out.push('…');
        out
    } else {
        text.to_string()
    }
}

/// An aggregate instance as a step names it: its stream, and its aggregate.
#[derive(Clone)]
pub(crate) struct StreamId {
    pub(super) stream: StreamRef,
    pub(super) key: Key,
}

impl StreamId {
    pub(super) fn of<A: Aggregate>(instance: &Ref<A>) -> StreamId {
        StreamId { stream: instance.stream(), key: Key::of::<A>(A::NAME) }
    }
    /// An instance of an aggregate of a model defined at run time: the
    /// stream's name names the aggregate.
    pub(super) fn named(stream: &StreamRef) -> StreamId {
        StreamId { key: Key::named(stream.origin().name().clone()), stream: stream.clone() }
    }
    /// The aggregate whose instance it is.
    pub(super) fn aggregate(&self) -> &Name {
        self.stream.origin().name()
    }
}

/// How a `saga` step's expectation fails: what it expected, and where the run is.
pub(super) type SagaCheck = Rc<dyn Fn(Option<&RunStatus>) -> Result<(), (String, String)>>;

/// A step's text that depends on how the dialect writes values.
pub(crate) type Shown = Rc<dyn Fn(&dyn Dialect) -> String>;

pub(super) type Provider = Computes<Rc<dyn Any>>;

/// What computes a value from the command about to be sent, or says why it could not.
pub(crate) type Computes<T> = Rc<dyn Fn(&Sent<'_>) -> Result<T, String>>;

#[derive(Clone)]
pub(crate) enum Step {
    Given {
        stream: StreamId,
        /// The events, on one line.
        shown: Shown,
        /// Commits the events on the instance of the model's aggregate at the
        /// place given: how many events it holds after, or why it committed
        /// none (an event the aggregate does not declare).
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
        /// Holds a view key's emitted events (a `Vec<Emission<V>>`, if any)
        /// against the step: the expected and the actual, when they do not pass.
        check: Rc<CheckEmitted>,
    },
    Streamed {
        stream: StreamSpec,
        key: String,
        /// The expected entries, on one line.
        shown: Shown,
        /// Holds a stream key's entries (a `Vec<Entry<St>>`, if any), from the
        /// step's cursor, against the step: the new cursor, or why it does not pass.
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
        /// How the call ended.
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
        /// Runs it, under the step's own id unless its options name one:
        /// why it changed nothing, when it did not.
        run: Rc<Revise>,
        /// The `then`s after it see nothing of it (upstream's `quietly`).
        quietly: bool,
    },
    /// A service provided by its name to every step after it, beside those
    /// provided before (`.provide("name", value)`).
    Provide {
        /// The service's name.
        service: Name,
        /// Each service it provides, under its key.
        services: Services,
        /// What it provides, as the story writes it.
        shown: String,
    },
    /// A check of what the system holds, named, that reads it through a probe.
    Holds {
        name: Name,
        check: ProbeCheck,
        /// Its probe asks with what the run provided
        /// ([`AsProvided`](crate::story::AsProvided)), as a typed story's
        /// `holds_as_provided` and a dynamic story's `holds` do.
        as_provided: bool,
    },
    /// A value the run's handlers share (a store), held against a check.
    Resource {
        resource: Name,
        /// Holds the run's resources against the step: why it does not pass.
        check: Rc<CheckResources>,
    },
    ProvideWith {
        service: Name,
        key: ServiceKey,
        make: Provider,
    },
    /// What a story carries from here on, instead of what it carried before:
    /// what a typed story's type says ([`Story::provide`](crate::story::Story::provide)),
    /// whose steps take what they declare of it as they are written, or the
    /// values a driver's verification sends with from here on.
    Carry {
        carrier: Name,
        /// What it gives a step that declares nothing, provided.
        contexts: Services,
        /// The value, as the story writes it; none for one `provide_with`
        /// computes at each `when`.
        shown: Option<String>,
    },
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

/// The services `provided` so far, with what a typed story's step takes of
/// what it carries laid over them.
pub(crate) fn with_carried(provided: &Services, carried: Option<&Services>) -> Services {
    carried.map_or_else(|| provided.clone(), |carried| provided.clone().overlaid(carried))
}

impl Carried {
    /// The request contexts, for the command `sent`; or why they could not be computed.
    pub(crate) fn at(&self, sent: &Sent<'_>) -> Result<Services, String> {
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
            Step::Provide { .. } | Step::ProvideWith { .. } | Step::Carry { .. } => {
                StepKind::Provide
            }
            Step::Resource { .. } => StepKind::Resource,
            Step::Holds { .. } => StepKind::Holds,
        }
    }

    /// Whether it looks inside the model (its history, events, states,
    /// views, calls, sagas, command ids): a step only the model in memory runs.
    pub(crate) fn looks_inside(&self) -> bool {
        !matches!(
            self,
            Step::When { command_id: None, carried: None | Some(Carried::Value(_)), .. }
                | Step::Rejected { .. }
                | Step::Replied { .. }
                | Step::Query(_)
                | Step::Clock { .. }
                | Step::Advance { .. }
                | Step::Provide { .. }
                | Step::Carry { shown: Some(_), .. }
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
            Step::View { view, key, check } => {
                format!("{view}({key}){}", check.as_ref().map_or(": none".to_string(), checked))
            }
            Step::Emitted { view, key, shown, .. } => match shown {
                Some(shown) => format!("{view}({key}): {}", shown(dialect)),
                None => format!("{view}({key})"),
            },
            Step::Streamed { stream, key, shown, .. } => {
                format!("{}/{key}: {}", stream.name, shown(dialect))
            }
            Step::Read(step) => format!(
                "{}({}){}",
                step.read.of(),
                step.key,
                match &step.expect {
                    ReadExpect::Reads(check) => checked(check),
                    ReadExpect::Nothing => ": none".to_string(),
                    ReadExpect::Rejection => String::new(),
                }
            ),
            Step::Query(step) => format!(
                "{} {}{}",
                step.query,
                brief(&step.input),
                step.shown
                    .as_ref()
                    .map_or_else(String::new, |shown| format!(": {}", shown(dialect)))
            ),
            Step::Call { op, .. } => op.call_name(),
            Step::Answer { op, answer } => format!(
                "{} → {}",
                op.call_name(),
                match answer {
                    Exit::Success(value) => brief(value),
                    Exit::Failure(error) => format!("fail {}", brief(error)),
                    Exit::Die(_) => "die".to_string(),
                }
            ),
            Step::Returned { op, expected } => format!(
                "{} → {}",
                op.call_name(),
                match expected {
                    Ending::Returned(value) => brief(value),
                    Ending::Failed(error) => format!("failed {}", brief(error)),
                    Ending::Died => "died".to_string(),
                }
            ),
            Step::Clock { at } => at.describe(),
            Step::Advance { by } => by.describe(),
            Step::Shred { subject } => subject.clone(),
            Step::Start { saga, key, .. } => format!("{saga} {key:?}"),
            Step::Signal { saga, key, signal, value } => {
                format!("{saga} {key:?}: {signal} = {}", brief(value))
            }
            Step::Saga { saga, key, status, .. } => format!("{saga} {key:?}: {status}"),
            Step::Provide { service, .. }
            | Step::Carry { carrier: service, shown: Some(_), .. } => service.to_string(),
            Step::Resource { resource, .. } => resource.to_string(),
            Step::ProvideWith { service, .. }
            | Step::Carry { carrier: service, shown: None, .. } => {
                format!("{service} = (computed at each when)")
            }
            Step::Holds { name, .. } => name.to_string(),
        }
    }
}
