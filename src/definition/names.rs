//! How a problem names the blocks it is about.

use crate::block::Name;
use std::fmt;

/// A block a problem is about: its kind and its name. `K` is the kinds the
/// place allows: any ([`BlockKind`]), or only those that take a source's
/// events ([`Consumer`]), decide a command ([`Decider`]) or name an
/// aggregate ([`OnAggregate`]).
/// See [the module's example](crate::model#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockRef<K = BlockKind> {
    /// What kind of block it is.
    pub kind: K,
    /// Its name.
    pub name: Name,
}

impl<K> BlockRef<K> {
    pub(crate) fn new(kind: K, name: &Name) -> BlockRef<K> {
        BlockRef { kind, name: name.clone() }
    }
}

/// What decides a command, shown as upstream's `ImplementedTwice` names it:
/// `Account`, `the decision Deposit`.
/// See [the module's example](crate::model#examples).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decider {
    /// An aggregate that lists the command.
    Aggregate,
    /// A decision, named after its command.
    Decision,
}

impl fmt::Display for BlockRef<Decider> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let BlockRef { kind, name } = self;
        match kind {
            Decider::Aggregate => write!(f, "{name}"),
            Decider::Decision => write!(f, "the decision {name}"),
        }
    }
}

/// A kind of block of a model, as a problem names it.
/// See [the module's example](crate::model#examples).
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

    pub(super) fn article(self) -> &'static str {
        match self {
            BlockKind::Aggregate => "an",
            _ => "a",
        }
    }
}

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

/// What takes a source's events. See [the module's example](crate::model#examples).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Consumer {
    /// A view: it folds the events.
    View,
    /// A policy: it reacts to the events.
    Policy,
    /// A projection: it consumes the events.
    Projection,
}

impl Consumer {
    pub(super) fn verb(self) -> &'static str {
        match self {
            Consumer::View => "folds",
            Consumer::Policy => "reacts to",
            Consumer::Projection => "consumes",
        }
    }
}

impl fmt::Display for BlockRef<Consumer> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let BlockRef { kind, name } = self;
        match kind {
            Consumer::View => write!(f, "the view {name}"),
            Consumer::Policy => write!(f, "the policy {name}"),
            Consumer::Projection => write!(f, "the projection {name}"),
        }
    }
}

/// A block that names one of the model's aggregates.
/// See [the module's example](crate::model#examples).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnAggregate {
    /// A decision: it reads the aggregate.
    Decision,
    /// A rewrite: it rewrites the aggregate's instances.
    Rewrite,
    /// A compaction: it compacts the aggregate's instances.
    Compaction,
    /// A relation of the model: it relates the aggregate's instances.
    Relation,
}

impl fmt::Display for BlockRef<OnAggregate> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let BlockRef { kind, name } = self;
        match kind {
            OnAggregate::Decision => write!(f, "the decision {name} reads"),
            OnAggregate::Rewrite => write!(f, "the rewrite {name} rewrites"),
            OnAggregate::Compaction => write!(f, "the compaction {name} compacts"),
            OnAggregate::Relation => write!(f, "the relation {name} relates"),
        }
    }
}

/// Why a source a block lists is not one of the model's.
/// See [the module's example](crate::model#examples).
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
