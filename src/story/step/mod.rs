//! A story's steps, as a scenario records them: one [`Step`] per step, and
//! what the steps of each family hold, in a file per family.

mod calls;
mod commands;
mod reads;
mod revisions;

use crate::aggregate::{Aggregate, Ref};
use crate::dynamic::{Advance, ClockAt, Key, Name, ServiceKey, StreamRef, StreamSpec, Val};
use crate::message::Exit;
use crate::model::Services;
use crate::query::PageOptions;
use crate::query::Query;
use crate::runtime::{RunStatus, Shared};
use crate::saga::Saga;
use crate::view::View;
use std::any::Any;
use std::fmt::Debug;
use std::rc::Rc;

use super::{Dialect, ExpectedEvents};

pub(super) use calls::{Ending, Op, named, shown};
pub use commands::Sent;
pub(super) use commands::{CommitGiven, shown_events};
pub(crate) use commands::{Outcome, Sending};
pub use reads::Check;
pub(crate) use reads::QueryExpect;
pub(super) use reads::{CheckEmitted, CheckEntries, CheckResources, Checking};
pub use revisions::Quietly;
pub(super) use revisions::{Revise, Revising};

/// A value on one line of a report, as the dialect writes it.
pub(crate) fn summarize(dialect: &dyn Dialect, value: &dyn Debug) -> String {
    clip(&dialect.brief(value), 80)
}

/// Values on one line of a report, or `none` when there are none.
pub(super) fn summarize_all(dialect: &dyn Dialect, values: &[&dyn Debug], none: &str) -> String {
    let briefs: Vec<String> = values.iter().map(|value| dialect.brief(*value)).collect();
    one_line(&briefs, none)
}

/// Items on one line of a report, or `none` when there are none.
fn one_line(items: &[String], none: &str) -> String {
    if items.is_empty() {
        none.to_string()
    } else {
        clip(&items.join(", "), 80)
    }
}

/// Text cut to `max` characters, the last one an ellipsis.
pub(super) fn clip(text: &str, max: usize) -> String {
    if text.chars().count() > max {
        let mut out: String = text.chars().take(max - 1).collect();
        out.push('…');
        out
    } else {
        text.to_string()
    }
}

/// A view or a saga as a step names it: by its name, and by its type, which
/// must be the model's of that name.
#[derive(Clone)]
pub(super) struct Named {
    pub(super) name: Name,
    /// What the model knows it by.
    pub(super) key: Key,
}

impl Named {
    pub(super) fn view<V: View>() -> Named {
        Named {
            name: Name::of_static(V::NAME),
            key: Key::of::<V>(),
        }
    }
    pub(super) fn query<Q: Query>() -> Named {
        Named {
            name: Name::of_static(Q::NAME),
            key: Key::of::<Q>(),
        }
    }
    pub(super) fn saga<S: Saga>() -> Named {
        Named {
            name: Name::of_static(S::NAME),
            key: Key::of::<S>(),
        }
    }
    /// A block of a model defined at run time, by its name.
    pub(super) fn of_name(name: Name) -> Named {
        Named {
            key: Key::Named(name.clone()),
            name,
        }
    }
}

impl std::fmt::Display for Named {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

#[derive(Clone)]
pub(super) struct StreamId {
    /// The instance's stream.
    pub(super) stream: StreamRef,
    /// What the model knows the aggregate by: the model's aggregate of the
    /// name must be it.
    pub(super) key: Key,
}

impl StreamId {
    pub(super) fn of<A: Aggregate>(instance: &Ref<A>) -> StreamId {
        StreamId {
            stream: instance.stream(),
            key: Key::of::<A>(),
        }
    }
    /// An instance of an aggregate of a model defined at run time: the
    /// stream's name names the aggregate.
    pub(super) fn named(stream: &StreamRef) -> StreamId {
        StreamId {
            key: Key::Named(stream.origin().name().clone()),
            stream: stream.clone(),
        }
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

pub(super) type Provider = Rc<dyn Fn(&Sent<'_>) -> Result<Rc<dyn Any>, String>>;

/// Starts a saga run on the runtime, with the services provided so far.
pub(super) type StartSaga = dyn Fn(&Shared, &Services);

#[derive(Clone)]
pub(super) enum Step {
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
        view: Named,
        key: String,
        check: Option<Check>,
    },
    Emitted {
        view: Named,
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
    Query {
        query: Name,
        /// What the model knows the query by.
        key: Key,
        input: Val,
        page: PageOptions,
        /// What it expects, on one line (`: rows`), or nothing for a check or a rejection.
        shown: Option<Shown>,
        expect: QueryExpect,
    },
    Call {
        op: Op,
        /// Whether these are the arguments the step expects.
        matches: Rc<dyn Fn(&Val) -> bool>,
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
        saga: Named,
        key: String,
        start: Rc<StartSaga>,
    },
    Signal {
        saga: Named,
        key: String,
        signal: Name,
        value: Val,
    },
    Saga {
        saga: Named,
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
    Provide {
        service: Name,
        key: ServiceKey,
        value: Rc<dyn Any>,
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
}

impl Step {
    pub(super) fn kind(&self) -> &'static str {
        match self {
            Step::Given { .. } => "Given",
            Step::When { .. } => "When",
            Step::Then { .. } => "Then",
            Step::Rejected { .. } => "Rejected",
            Step::Replied { .. } => "Replied",
            Step::State { .. } => "State",
            Step::View { .. } => "View",
            Step::Emitted { .. } => "Emitted",
            Step::Streamed { .. } => "Streamed",
            Step::Query { .. } => "Query",
            Step::Call { .. } => "Call",
            Step::Answer { .. } => "Answer",
            Step::Returned { .. } => "Returned",
            Step::Clock { .. } => "Clock",
            Step::Advance { .. } => "Advance",
            Step::Shred { .. } => "Shred",
            Step::Start { .. } => "Start",
            Step::Signal { .. } => "Signal",
            Step::Saga { .. } => "Saga",
            Step::Revise { kind, .. } => match kind {
                Revising::Rewrite => "Rewrite",
                Revising::Compact => "Compact",
            },
            Step::Provide { .. } | Step::ProvideWith { .. } => "Provide",
            Step::Resource { .. } => "Resource",
        }
    }

    /// A one-line summary of the step, before it runs.
    pub(super) fn describe(&self, dialect: &dyn Dialect) -> String {
        let brief = |value: &dyn Debug| summarize(dialect, value);
        let checked = |check: &Check| check.described(dialect);
        match self {
            Step::Given { stream, shown, .. } | Step::Revise { stream, shown, .. } => {
                format!("{}: {}", stream.stream, shown(dialect))
            }
            Step::When { command, .. } => brief(command),
            Step::Then { stream, events } => {
                format!("{}: {}", stream.stream, shown_events(dialect, events))
            }
            Step::Rejected { rejection } => brief(rejection),
            Step::Replied { reply } => brief(reply),
            Step::State { stream, check } => format!("{}{}", stream.stream, checked(check)),
            Step::View { view, key, check } => format!(
                "{view}({key}){}",
                check.as_ref().map_or(": none".to_string(), checked)
            ),
            Step::Emitted {
                view, key, shown, ..
            } => match shown {
                Some(shown) => format!("{view}({key}): {}", shown(dialect)),
                None => format!("{view}({key})"),
            },
            Step::Streamed {
                stream, key, shown, ..
            } => format!("{}/{key}: {}", stream.name, shown(dialect)),
            Step::Query {
                query,
                input,
                shown,
                ..
            } => format!(
                "{query} {}{}",
                brief(input),
                shown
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
            Step::Signal {
                saga,
                key,
                signal,
                value,
            } => format!("{saga} {key:?}: {signal} = {}", brief(value)),
            Step::Saga {
                saga, key, status, ..
            } => format!("{saga} {key:?}: {status}"),
            Step::Provide { service, .. } => service.to_string(),
            Step::Resource { resource, .. } => resource.to_string(),
            Step::ProvideWith { service, .. } => format!("{service} = (computed at each when)"),
        }
    }
}
