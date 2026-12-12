//! What a host's operations fail with: each a typed result.

use crate::aggregate::CommandIdReused;
use crate::block::StreamRef;
use crate::definition::{DefinitionError, NotInModel};
use crate::dynamic::Fault;
use crate::message::Defect;
use crate::rewrite::{CompactionLossy, InvariantBroken};
use crate::runtime;
use crate::time::Timestamp;
use std::fmt;

/// A failure of the run a host keeps (upstream's `Control.failures`): a
/// policy's reaction, a scheduled command or a projection's handler that
/// died, or a view or projection that broke its declaration. The host goes
/// on; its embedder reads them with [`failures`](super::Host::failures).
#[derive(Clone, Debug, PartialEq)]
pub struct Failure(pub(crate) runtime::Failure);

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for Failure {}

/// Why a host could not be built: the model's handlers as they were built.
#[derive(Clone, Debug)]
pub enum BuildError {
    /// A factory of a handler faulted.
    Faulted(Fault),
    /// The handlers refuse the model: a projection a rewrite of it reaches
    /// does not follow its rewrites (upstream's `MissingRewriteHandler`, as
    /// its model's Layer is built).
    Refused(DefinitionError),
}

impl From<Fault> for BuildError {
    fn from(fault: Fault) -> BuildError {
        BuildError::Faulted(fault)
    }
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BuildError::Faulted(fault) => fault.halting().fmt(f),
            BuildError::Refused(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for BuildError {}

/// Why a command sent through a host was not accepted.
#[derive(Clone, Debug)]
pub enum SendError<R> {
    /// What decides it refused it.
    Rejected(R),
    /// Its caller named an id another command was accepted under: it was
    /// not applied (upstream's `CommandIdReused`).
    CommandIdReused(CommandIdReused),
    /// Nothing in the model decides it (upstream's `DefinitionError`, a die).
    NotInModel(NotInModel),
    /// A defect: it recorded an event its aggregate does not store, or one
    /// that breaks an invariant the host enforces.
    Defect(Defect),
    /// A host callback's fault, which halted the host.
    Faulted(Fault),
}

impl<R> SendError<R> {
    /// The same error, its rejection mapped by `f`.
    pub fn map_rejected<S>(self, f: impl FnOnce(R) -> S) -> SendError<S> {
        match self {
            SendError::Rejected(rejection) => SendError::Rejected(f(rejection)),
            SendError::CommandIdReused(reused) => SendError::CommandIdReused(reused),
            SendError::NotInModel(why) => SendError::NotInModel(why),
            SendError::Defect(defect) => SendError::Defect(defect),
            SendError::Faulted(fault) => SendError::Faulted(fault),
        }
    }
}

impl<R: fmt::Debug> fmt::Display for SendError<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SendError::Rejected(rejection) => write!(f, "rejected with {rejection:?}"),
            SendError::CommandIdReused(reused) => reused.fmt(f),
            SendError::NotInModel(why) => why.fmt(f),
            SendError::Defect(defect) => defect.fmt(f),
            SendError::Faulted(fault) => fault.halting().fmt(f),
        }
    }
}

impl<R: fmt::Debug> std::error::Error for SendError<R> {}

/// Why a query a host was asked did not answer.
#[derive(Clone, Debug)]
pub enum QueryError<R> {
    /// It refused the caller.
    Rejected(R),
    /// The model has no such query.
    NotInModel(NotInModel),
    /// A defect: its handler died, or answered a value of another type.
    Defect(Defect),
    /// A host callback's fault, which halted the host.
    Faulted(Fault),
}

impl<R: fmt::Debug> fmt::Display for QueryError<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            QueryError::Rejected(rejection) => write!(f, "rejected with {rejection:?}"),
            QueryError::NotInModel(why) => why.fmt(f),
            QueryError::Defect(defect) => defect.fmt(f),
            QueryError::Faulted(fault) => fault.halting().fmt(f),
        }
    }
}

impl<R: fmt::Debug> std::error::Error for QueryError<R> {}

/// Why a command could not be scheduled.
#[derive(Clone, Debug)]
pub enum ScheduleError {
    /// Nothing in the model decides it.
    NotInModel(NotInModel),
    /// A defect: a decision decides it (only an aggregate's command is
    /// scheduled).
    Defect(Defect),
    /// A host callback's fault, which halted the host.
    Faulted(Fault),
}

impl fmt::Display for ScheduleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScheduleError::NotInModel(why) => why.fmt(f),
            ScheduleError::Defect(defect) => defect.fmt(f),
            ScheduleError::Faulted(fault) => fault.halting().fmt(f),
        }
    }
}

impl std::error::Error for ScheduleError {}

/// Why a rewrite changed nothing.
#[derive(Clone, Debug)]
pub enum RewriteError {
    /// The state it would leave breaks one of the aggregate's invariants.
    InvariantBroken(InvariantBroken),
    /// A defect: the model does not list it, or a replacement is an event
    /// the aggregate does not store.
    Defect(Defect),
    /// A host callback's fault, which halted the host.
    Faulted(Fault),
}

impl fmt::Display for RewriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RewriteError::InvariantBroken(broken) => broken.fmt(f),
            RewriteError::Defect(defect) => defect.fmt(f),
            RewriteError::Faulted(fault) => fault.halting().fmt(f),
        }
    }
}

impl std::error::Error for RewriteError {}

/// Why a compaction compacted nothing.
#[derive(Clone, Debug)]
pub enum CompactError {
    /// Folding its roll-up does not give the instance's state back.
    Lossy(CompactionLossy),
    /// A defect: the model does not list it, its roll-up is not the
    /// aggregate's to store, or its `archive` failed.
    Defect(Defect),
    /// A host callback's fault, which halted the host.
    Faulted(Fault),
}

impl fmt::Display for CompactError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CompactError::Lossy(lossy) => lossy.fmt(f),
            CompactError::Defect(defect) => defect.fmt(f),
            CompactError::Faulted(fault) => fault.halting().fmt(f),
        }
    }
}

impl std::error::Error for CompactError {}

/// Why a saga run's result is not its output.
#[derive(Clone, Debug, PartialEq)]
pub enum SagaError<R> {
    /// The run ended with its rejection.
    Rejected(R),
    /// The run died with a defect.
    Died(Defect),
    /// The run was interrupted.
    Interrupted,
    /// The model runs no such saga.
    NotInModel(NotInModel),
    /// A defect of the asking: the run ended with a value of another type.
    Defect(Defect),
}

impl<R: fmt::Debug> fmt::Display for SagaError<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SagaError::Rejected(rejection) => write!(f, "rejected with {rejection:?}"),
            SagaError::Died(defect) => write!(f, "the run died: {defect}"),
            SagaError::Interrupted => f.write_str("the run was interrupted"),
            SagaError::NotInModel(why) => why.fmt(f),
            SagaError::Defect(defect) => defect.fmt(f),
        }
    }
}

impl<R: fmt::Debug> std::error::Error for SagaError<R> {}

/// Why a settle stopped short of idle.
#[derive(Clone, Debug)]
pub enum SettleError {
    /// A host callback's fault halted the host.
    Faulted(Fault),
    /// It kept running: a policy or a saga loops.
    DidNotSettle,
    /// An adapter's call, in the middle of a unit, settled the host again:
    /// units never run inside one another.
    Reentered,
}

impl fmt::Display for SettleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SettleError::Faulted(fault) => fault.halting().fmt(f),
            SettleError::DidNotSettle => {
                f.write_str("the domain did not settle (a policy or a saga is looping?)")
            }
            SettleError::Reentered => f.write_str(
                "the host was settled from inside its own settle (by an adapter's call?)",
            ),
        }
    }
}

impl std::error::Error for SettleError {}

/// The clock was set earlier than it is: it only moves forward.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockMovedBack {
    /// The time on the clock.
    pub now: Timestamp,
    /// The earlier time the clock was set to.
    pub at: Timestamp,
}

impl fmt::Display for ClockMovedBack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the clock cannot move back, from {} to {}", self.now.to_iso(), self.at.to_iso())
    }
}

impl std::error::Error for ClockMovedBack {}

/// Why a rewrite's receipt is not yet reflected by everything built from
/// its instance (upstream's `rewritten` timing out with
/// `ConsistencyTimeout`): on this runtime revisions are taken as the
/// rewrite runs, so they never will be.
#[derive(Clone, Debug, PartialEq)]
pub enum NotRewritten {
    /// No run under the receipt's id ran on its instance.
    NeverRan {
        /// The stream of the instance the receipt names.
        stream: StreamRef,
        /// The receipt's id, which no run on the instance ran under.
        rewrite_id: String,
    },
    /// A view or a projection failed taking the run's revisions.
    Untaken {
        /// The stream of the instance the rewrite ran on.
        stream: StreamRef,
        /// The id the run ran under.
        rewrite_id: String,
        /// What each view or projection failed with as it took the run's revisions.
        failures: Vec<Failure>,
    },
}

impl fmt::Display for NotRewritten {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotRewritten::NeverRan { stream, rewrite_id } => {
                write!(f, "no rewrite ran on {stream} under the id {rewrite_id}")
            }
            NotRewritten::Untaken { stream, rewrite_id, failures } => {
                write!(f, "the rewrite {rewrite_id} of {stream} was not taken:")?;
                failures.iter().try_for_each(|failure| write!(f, " {failure}."))
            }
        }
    }
}

impl std::error::Error for NotRewritten {}
