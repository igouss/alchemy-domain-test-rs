//! How a problem names the blocks it is about: what decides a command, a
//! kind of block, what takes a source's events, a block on an aggregate,
//! and a source that is missing.

use crate::dynamic::Name;
use std::fmt;

/// What decides a command: an aggregate, or a decision, by name. Shown as
/// upstream's `ImplementedTwice` names it: `Account`, `the decision Deposit`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decider {
    /// An aggregate that lists the command, by its name.
    Aggregate(Name),
    /// A decision, by its name, which is its command's.
    Decision(Name),
}

impl fmt::Display for Decider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Decider::Aggregate(name) => write!(f, "{name}"),
            Decider::Decision(name) => write!(f, "the decision {name}"),
        }
    }
}

/// A kind of block of a model, as a problem names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    /// An aggregate, which decides commands.
    Aggregate,
    /// A view, a read model keyed by what it is about.
    View,
    /// A policy, which reacts to events.
    Policy,
    /// A projection, which consumes events into a store it owns.
    Projection,
    /// A stream, a keyed log a projection writes.
    Stream,
    /// A query, a question a client asks across keys.
    Query,
    /// A rewrite of the events an instance recorded.
    Rewrite,
    /// A compaction of an instance's history into a roll-up.
    Compaction,
    /// A saga, a process with steps and waits.
    Saga,
    /// A rule of the model's: an invariant, a relation, an `eventually` or
    /// a `sometimes`.
    ModelRule,
}

impl BlockKind {
    /// How "two ... are named" names several of it.
    pub(super) fn several(self) -> &'static str {
        match self {
            BlockKind::Aggregate => "aggregates",
            BlockKind::View => "views",
            BlockKind::Policy => "policies",
            BlockKind::Projection => "projections",
            BlockKind::Stream => "streams",
            BlockKind::Query => "queries",
            BlockKind::Rewrite => "rewrites",
            BlockKind::Compaction => "compactions",
            BlockKind::Saga => "sagas",
            BlockKind::ModelRule => "of the model's rules",
        }
    }

    /// The article before it: `an aggregate`, `a view`.
    pub(super) fn article(self) -> &'static str {
        match self {
            BlockKind::Aggregate => "an",
            _ => "a",
        }
    }
}

/// One of it, as a problem names it: `aggregate`, `view`.
impl fmt::Display for BlockKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            BlockKind::Aggregate => "aggregate",
            BlockKind::View => "view",
            BlockKind::Policy => "policy",
            BlockKind::Projection => "projection",
            BlockKind::Stream => "stream",
            BlockKind::Query => "query",
            BlockKind::Rewrite => "rewrite",
            BlockKind::Compaction => "compaction",
            BlockKind::Saga => "saga",
            BlockKind::ModelRule => "rule of the model's",
        })
    }
}

/// What takes a source's events: a view folds them, a policy reacts to
/// them, a projection consumes them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Consumer {
    /// A view, by its name: it folds the events.
    View(Name),
    /// A policy, by its name: it reacts to the events.
    Policy(Name),
    /// A projection, by its name: it consumes the events.
    Projection(Name),
}

impl Consumer {
    /// What it does with a source.
    pub(super) fn verb(&self) -> &'static str {
        match self {
            Consumer::View(_) => "folds",
            Consumer::Policy(_) => "reacts to",
            Consumer::Projection(_) => "consumes",
        }
    }
}

/// `the view AccountSummary`.
impl fmt::Display for Consumer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Consumer::View(name) => write!(f, "the view {name}"),
            Consumer::Policy(name) => write!(f, "the policy {name}"),
            Consumer::Projection(name) => write!(f, "the projection {name}"),
        }
    }
}

/// A block that names one of the model's aggregates: a decision reads it, a
/// rewrite rewrites it, a compaction compacts it, a relation relates it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OnAggregate {
    /// A decision, by its name: it reads the aggregate.
    Decision(Name),
    /// A rewrite, by its name: it rewrites the aggregate's instances.
    Rewrite(Name),
    /// A compaction, by its name: it compacts the aggregate's instances.
    Compaction(Name),
    /// A relation of the model, by its name: it relates the aggregate's instances.
    Relation(Name),
}

/// `the decision Transfer reads`.
impl fmt::Display for OnAggregate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OnAggregate::Decision(name) => write!(f, "the decision {name} reads"),
            OnAggregate::Rewrite(name) => write!(f, "the rewrite {name} rewrites"),
            OnAggregate::Compaction(name) => write!(f, "the compaction {name} compacts"),
            OnAggregate::Relation(name) => write!(f, "the relation {name} relates"),
        }
    }
}

/// Why a source a block lists is not one of the model's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MissingSource {
    /// No aggregate of the model has its name.
    NoAggregate(Name),
    /// The model's aggregate of its name is of another type.
    OtherAggregate(Name),
    /// No view of the model has its name.
    NoView(Name),
    /// The model's view of its name is of another type.
    OtherView(Name),
}

impl fmt::Display for MissingSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MissingSource::NoAggregate(name) => {
                write!(f, "{name}, which is not an aggregate of the model")
            }
            MissingSource::OtherAggregate(name) => {
                write!(f, "{name}, another type than the model's aggregate of that name")
            }
            MissingSource::NoView(name) => {
                write!(f, "the events of {name}, which is not a view of the model")
            }
            MissingSource::OtherView(name) => {
                write!(f, "the events of {name}, another type than the model's view of that name")
            }
        }
    }
}
