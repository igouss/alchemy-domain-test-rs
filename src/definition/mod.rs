//! What is wrong with a model's declaration: each problem `build` finds,
//! and a block an entry point names that the model does not have.

use crate::dynamic::{Name, Origin};
use std::fmt;

/// What decides a command: an aggregate, or a decision, by name. Shown as
/// upstream's `ImplementedTwice` names it: `Account`, `the decision Deposit`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decider {
    Aggregate(Name),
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
    Aggregate,
    View,
    Policy,
    Projection,
    Stream,
    Query,
    Rewrite,
    Compaction,
    Saga,
    /// A rule of the model's: an invariant, a relation, an `eventually` or
    /// a `sometimes`.
    ModelRule,
}

impl BlockKind {
    /// How "two ... are named" names several of it.
    fn several(self) -> &'static str {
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
    fn article(self) -> &'static str {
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
    View(Name),
    Policy(Name),
    Projection(Name),
}

impl Consumer {
    /// What it does with a source.
    fn verb(&self) -> &'static str {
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
    Decision(Name),
    Rewrite(Name),
    Compaction(Name),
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

/// A block an entry point (a step, a send, a decision's read) names that
/// the model does not have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotInModel {
    /// The model has no block of that kind and name.
    Absent { model: String, kind: BlockKind, name: Name },
    /// The model's block of that kind and name is of another type than
    /// the one named.
    OtherType { model: String, kind: BlockKind, name: Name },
    /// Nothing in the model decides the command.
    Undecided { model: String, command: Name },
}

impl fmt::Display for NotInModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotInModel::Absent { model, kind, name } => {
                write!(f, "the model {model} has no {kind} {name}")
            }
            NotInModel::OtherType { model, kind, name } => {
                write!(f, "the model {model} has {} {kind} {name} of another type", kind.article())
            }
            NotInModel::Undecided { model, command } => write!(
                f,
                "nothing in the model {model} decides {command}: list it in its aggregate's commands, or host the decision of it"
            ),
        }
    }
}

impl std::error::Error for NotInModel {}

/// One problem in a model's declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DefinitionProblem {
    /// The model's name is empty.
    Unnamed,
    /// An aggregate's or a view's name, which names its streams
    /// (`name/id`), is empty or holds a `/`.
    BadName { kind: BlockKind, name: Name },
    /// Two blocks of a kind share a name.
    Duplicate { kind: BlockKind, name: Name },
    /// Two external operations share a system and a name.
    DuplicateOperation { system: Name, name: Name },
    /// Two invariants of an aggregate share a name.
    TwoInvariants { aggregate: Name, rule: Name },
    /// A transition of an aggregate shares its name with another of its rules.
    TwoRules { aggregate: Name, rule: Name },
    /// Two blocks decide one command (upstream's `ImplementedTwice`): two
    /// aggregates, an aggregate and a decision, or two decisions, which are
    /// named after their command.
    ImplementedTwice { command: Name, first: Decider, second: Decider },
    /// An aggregate lists a command twice.
    ListedTwice { aggregate: Name, command: Name },
    /// A view, a policy or a projection lists a source twice.
    SourceTwice { consumer: Consumer, origin: Origin },
    /// A policy or a projection lists no source.
    NoSources { consumer: Consumer },
    /// A source a view, a policy or a projection lists is not the model's.
    MissingSource { consumer: Consumer, missing: MissingSource },
    /// A projection follows the rewrites of a source it does not consume.
    FollowsUnconsumed { projection: Name, origin: Origin },
    /// A projection writes a stream of the name of one of the model's,
    /// of another type.
    ForeignStream { projection: Name, stream: Name },
    /// A projection writes a stream the model does not have.
    UnknownStream { projection: Name, stream: Name },
    /// Two projections write one stream (upstream's `TwoWriters`).
    TwoWriters { stream: Name, first: Name, second: Name },
    /// A decision, a rewrite, a compaction or a relation names an aggregate
    /// the model does not have.
    Unhosted { by: OnAggregate, why: NotInModel },
    /// Views that fold each other's emitted events in a cycle, the first
    /// one again at the end.
    ViewCycle(Vec<Name>),
    /// A rewrite changes events a projection is given, and the projection's
    /// handler, as a run builds it, does not follow its source's rewrites
    /// (upstream's `MissingRewriteHandler`).
    MissingRewriteHandler { projection: Name, rewrite: Name },
    /// Two blocks the model calls by one name: aggregates and views (one
    /// namespace of streams, `name/id`), streams, queries and aggregates'
    /// commands (upstream's `DuplicateName`, Kernel.ts: a query is called
    /// beside them).
    DuplicateName { name: Name },
    /// A query waits for a projection, a view or a stream the model does not
    /// hold (upstream's `UnknownWait`).
    UnknownWait { query: Name, read: Name },
    /// A policy or a projection takes an event by tag that none of its
    /// sources emits (upstream's `NoEmitter`).
    NoEmitter { consumer: Consumer, sources: Vec<Name>, event: Name },
    /// A view or a stream guards its reads, declaring a request context or
    /// rejections, and has no validator to judge them (upstream's
    /// `UnvalidatedRead`).
    UnvalidatedRead { entity: Name },
}

impl fmt::Display for DefinitionProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DefinitionProblem::Unnamed => f.write_str("the model has no name"),
            DefinitionProblem::BadName { kind, name } => {
                write!(f, "the {kind} name {name:?} is empty or holds a '/'")
            }
            DefinitionProblem::Duplicate { kind, name } => {
                write!(f, "two {} are named {name}", kind.several())
            }
            DefinitionProblem::DuplicateOperation { system, name } => {
                write!(f, "two operations are named {system}.{name}")
            }
            DefinitionProblem::TwoInvariants { aggregate, rule } => {
                write!(f, "{aggregate} has two invariants named {rule}")
            }
            DefinitionProblem::TwoRules { aggregate, rule } => {
                write!(f, "{aggregate} has two rules named {rule}")
            }
            DefinitionProblem::ImplementedTwice { command, first, second } => {
                write!(f, "{command} is implemented by {first} and by ")?;
                match second {
                    Decider::Decision(_) if second == first => f.write_str("another decision"),
                    _ => write!(f, "{second}"),
                }
            }
            DefinitionProblem::ListedTwice { aggregate, command } => {
                write!(f, "{aggregate} lists {command} twice")
            }
            DefinitionProblem::SourceTwice { consumer, origin } => {
                write!(f, "{consumer} {} {origin} twice", consumer.verb())
            }
            DefinitionProblem::NoSources { consumer } => {
                write!(f, "{consumer} {} nothing: list its sources", consumer.verb())
            }
            DefinitionProblem::MissingSource { consumer, missing } => {
                write!(f, "{consumer} {} {missing}", consumer.verb())
            }
            DefinitionProblem::FollowsUnconsumed { projection, origin } => write!(
                f,
                "the projection {projection} follows the rewrites of {origin}, which it does not consume: list it with from first"
            ),
            DefinitionProblem::ForeignStream { projection, stream } => write!(
                f,
                "the projection {projection} writes a stream named {stream} that is not the model's stream of that name"
            ),
            DefinitionProblem::UnknownStream { projection, stream } => write!(
                f,
                "the projection {projection} writes {stream}, which is not a stream of the model"
            ),
            DefinitionProblem::TwoWriters { stream, first, second } => write!(
                f,
                "{stream} has two writers, {first} and {second}: a stream key has exactly one"
            ),
            DefinitionProblem::Unhosted { by, why } => write!(f, "{by}: {why}"),
            DefinitionProblem::ViewCycle(cycle) => {
                let names: Vec<&str> = cycle.iter().map(Name::as_str).collect();
                write!(f, "the views {} fold each other's events in a cycle", names.join(" → "))
            }
            DefinitionProblem::DuplicateName { name } => {
                write!(f, "Two entities are named '{name}'")
            }
            DefinitionProblem::NoEmitter { consumer, sources, event } => {
                let sources: Vec<&str> = sources.iter().map(Name::as_str).collect();
                // Upstream names the consumer by its kind, capitalized.
                match consumer {
                    Consumer::View(name) => write!(f, "{name}"),
                    Consumer::Policy(name) => write!(f, "Policy {name}"),
                    Consumer::Projection(name) => write!(f, "Projection {name}"),
                }?;
                write!(f, ": none of {} emits '{event}'", sources.join(", "))
            }
            DefinitionProblem::UnknownWait { query, read } => {
                write!(f, "{query} waits for {read}, which is not in the Domain")
            }
            DefinitionProblem::UnvalidatedRead { entity } => write!(
                f,
                "{entity} declares request contexts or rejections, so it needs its validator: give it one with ReadGuard::validator"
            ),
            DefinitionProblem::MissingRewriteHandler { projection, rewrite } => write!(
                f,
                "{rewrite} changes events {projection} is given, and {projection} has no rewrite handler: implement Rewrites for it and list its source with `rewrites` (a rewrite that does nothing is still written down)"
            ),
        }
    }
}

/// Every problem in a model's declaration.
#[derive(Clone, Debug)]
pub struct DefinitionError {
    pub model: String,
    pub problems: Vec<DefinitionProblem>,
}

impl fmt::Display for DefinitionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the model {} is not well defined:", self.model)?;
        for problem in &self.problems {
            write!(f, "\n  - {problem}")?;
        }
        Ok(())
    }
}

impl std::error::Error for DefinitionError {}

#[cfg(test)]
mod tests;
