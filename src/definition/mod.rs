//! What is wrong with a model's declaration: each problem `build` finds,
//! and a block an entry point names that the model does not have.

mod names;

pub use names::{BlockKind, BlockRef, Consumer, Decider, MissingSource, OnAggregate};

use crate::block::{Name, Origin};
use std::fmt;

/// A block an entry point (a step, a send, a decision's read) names that
/// the model does not have. See [the module's example](crate::model#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotInModel {
    /// The model has no block of that kind and name.
    Absent {
        /// The model's name.
        model: String,
        /// The block named: its kind, and a name no block of the kind has.
        block: BlockRef,
    },
    /// The model's block of that kind and name is of another type than
    /// the one named.
    OtherType {
        /// The model's name.
        model: String,
        /// The block named: its kind, and the name the model's block and the one named share.
        block: BlockRef,
    },
    /// Nothing in the model decides the command.
    Undecided {
        /// The model's name.
        model: String,
        /// The command nothing decides.
        command: Name,
    },
}

impl fmt::Display for NotInModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotInModel::Absent { model, block: BlockRef { kind, name } } => {
                write!(f, "the model {model} has no {kind} {name}")
            }
            NotInModel::OtherType { model, block: BlockRef { kind, name } } => {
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

/// One problem in a model's declaration. See [the module's example](crate::model#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DefinitionProblem {
    /// The model's name is empty.
    Unnamed,
    /// An aggregate's or a view's name, which names its streams
    /// (`name/id`), is empty or holds a `/`.
    BadName(BlockRef),
    /// Two blocks of a kind share a name: the kind both are, and the name.
    Duplicate(BlockRef),
    /// Two external operations share a system and a name.
    DuplicateOperation {
        /// The system both operations are of.
        system: Name,
        /// The operation's name they share.
        name: Name,
    },
    /// Two invariants of an aggregate share a name.
    TwoInvariants {
        /// The aggregate both invariants are of.
        aggregate: Name,
        /// The name they share.
        rule: Name,
    },
    /// A transition of an aggregate shares its name with another of its rules.
    TwoRules {
        /// The aggregate the rules are of.
        aggregate: Name,
        /// The name the transition shares.
        rule: Name,
    },
    /// Two blocks decide one command (upstream's `ImplementedTwice`): two
    /// aggregates, an aggregate and a decision, or two decisions, which are
    /// named after their command.
    ImplementedTwice {
        /// The command decided twice.
        command: Name,
        /// One of the two blocks that decide it.
        first: BlockRef<Decider>,
        /// The other block that decides it.
        second: BlockRef<Decider>,
    },
    /// An aggregate lists a command twice.
    ListedTwice {
        /// The aggregate that lists it.
        aggregate: Name,
        /// The command listed twice.
        command: Name,
    },
    /// A view, a policy or a projection lists a source twice.
    SourceTwice {
        /// The view, policy or projection that lists it.
        consumer: BlockRef<Consumer>,
        /// The source listed twice: an aggregate, or a view's emitted events.
        origin: Origin,
    },
    /// A policy or a projection lists no source.
    NoSources {
        /// The policy or projection that lists none.
        consumer: BlockRef<Consumer>,
    },
    /// A source a view, a policy or a projection lists is not the model's.
    MissingSource {
        /// The view, policy or projection that lists it.
        consumer: BlockRef<Consumer>,
        /// The source, and whether the model lacks it or holds another type of its name.
        missing: MissingSource,
    },
    /// A projection follows the rewrites of a source it does not consume.
    FollowsUnconsumed {
        /// The projection that follows the rewrites.
        projection: Name,
        /// The source whose rewrites it follows, and whose events it does not consume.
        origin: Origin,
    },
    /// A projection is registered in batches of no input.
    EmptyBatch {
        /// The projection registered so.
        projection: Name,
    },
    /// A projection writes a stream of the name of one of the model's,
    /// of another type.
    ForeignStream {
        /// The projection that writes it.
        projection: Name,
        /// The name it writes under, which the model's stream of another type has.
        stream: Name,
    },
    /// A projection writes a stream the model does not have.
    UnknownStream {
        /// The projection that writes it.
        projection: Name,
        /// The name of the stream it writes.
        stream: Name,
    },
    /// Two projections write one stream (upstream's `TwoWriters`).
    TwoWriters {
        /// The stream both write.
        stream: Name,
        /// One of the two projections that write it.
        first: Name,
        /// The other projection that writes it.
        second: Name,
    },
    /// A decision, a rewrite, a compaction or a relation names an aggregate
    /// the model does not have.
    Unhosted {
        /// The block that names the aggregate, and how.
        by: BlockRef<OnAggregate>,
        /// How the model lacks it: no aggregate of the name, or one of another type.
        why: NotInModel,
    },
    /// Views that fold each other's emitted events in a cycle, the first
    /// one again at the end.
    ViewCycle(Vec<Name>),
    /// A rewrite changes events a projection is given, and the projection's
    /// handler, as a run builds it, does not follow its source's rewrites
    /// (upstream's `MissingRewriteHandler`).
    MissingRewriteHandler {
        /// The projection given the changed events.
        projection: Name,
        /// The rewrite that changes them.
        rewrite: Name,
    },
    /// Two blocks the model calls by one name: aggregates and views (one
    /// namespace of streams, `name/id`), streams, queries and aggregates'
    /// commands (upstream's `DuplicateName`, Kernel.ts: a query is called
    /// beside them).
    DuplicateName {
        /// The name the blocks share.
        name: Name,
    },
    /// A query waits for a projection, a view or a stream the model does not
    /// hold (upstream's `UnknownWait`).
    UnknownWait {
        /// The query that waits.
        query: Name,
        /// What it waits for: a projection, a view or a stream, by its name.
        read: BlockRef,
    },
    /// A policy or a projection takes an event by tag that none of its
    /// sources emits (upstream's `NoEmitter`).
    NoEmitter {
        /// The policy or projection that takes it.
        consumer: BlockRef<Consumer>,
        /// The names of its sources, none of which emits it.
        sources: Vec<Name>,
        /// The tag it takes the event by.
        event: Name,
    },
    /// A view or a stream guards its reads, declaring a request context or
    /// rejections, and has no validator to judge them (upstream's
    /// `UnvalidatedRead`).
    UnvalidatedRead {
        /// The view or stream that guards its reads.
        entity: BlockRef,
    },
}

impl fmt::Display for DefinitionProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DefinitionProblem::Unnamed => f.write_str("the model has no name"),
            DefinitionProblem::BadName(BlockRef { kind, name }) => {
                write!(f, "the {kind} name {name:?} is empty or holds a '/'")
            }
            DefinitionProblem::Duplicate(BlockRef { kind, name }) => {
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
                if second.kind == Decider::Decision && second == first {
                    f.write_str("another decision")
                } else {
                    write!(f, "{second}")
                }
            }
            DefinitionProblem::ListedTwice { aggregate, command } => {
                write!(f, "{aggregate} lists {command} twice")
            }
            DefinitionProblem::SourceTwice { consumer, origin } => {
                write!(f, "{consumer} {} {origin} twice", consumer.kind.verb())
            }
            DefinitionProblem::NoSources { consumer } => {
                write!(f, "{consumer} {} nothing: list its sources", consumer.kind.verb())
            }
            DefinitionProblem::MissingSource { consumer, missing } => {
                write!(f, "{consumer} {} {missing}", consumer.kind.verb())
            }
            DefinitionProblem::FollowsUnconsumed { projection, origin } => write!(
                f,
                "the projection {projection} follows the rewrites of {origin}, which it does not consume: list it in its sources too"
            ),
            DefinitionProblem::EmptyBatch { projection } => write!(
                f,
                "the projection {projection} is registered in batches of 0: a batch holds at least one input"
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
                let BlockRef { kind, name } = consumer;
                match kind {
                    Consumer::View => write!(f, "{name}"),
                    Consumer::Policy => write!(f, "Policy {name}"),
                    Consumer::Projection => write!(f, "Projection {name}"),
                }?;
                write!(f, ": none of {} emits '{event}'", sources.join(", "))
            }
            DefinitionProblem::UnknownWait { query, read } => {
                write!(f, "{query} waits for {}, which is not in the Domain", read.name)
            }
            DefinitionProblem::UnvalidatedRead { entity } => write!(
                f,
                "{} declares request contexts or rejections, so it needs its validator: give it one with ReadGuard::validator",
                entity.name
            ),
            DefinitionProblem::MissingRewriteHandler { projection, rewrite } => write!(
                f,
                "{rewrite} changes events {projection} is given, and {projection} has no rewrite handler: implement Rewrites for it and list its source with `rewrites` (a rewrite that does nothing is still written down)"
            ),
        }
    }
}

/// Every problem in a model's declaration. See [the model module's
/// example](crate::model#examples).
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DefinitionError {
    /// The name of the model refused.
    pub model: String,
    /// Each problem `build` found in its declaration.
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
