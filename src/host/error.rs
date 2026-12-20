//! What a host's operations fail with: one error, typed by the rejection of what can reject.

use crate::Defect;
use crate::Timestamp;
use crate::aggregate::CommandIdReused;
use crate::block::StreamRef;
use crate::definition::{DefinitionError, NotInModel};
use crate::dynamic::Fault;
use crate::effects::UnscheduleError;
use crate::rewrite::{CompactionLossy, InvariantBroken};
use crate::runtime::{self, Unbuilt, Unsettled};
use std::convert::Infallible;
use std::fmt;

/// A failure of the run a host keeps (upstream's `Control.failures`): a
/// policy's reaction, a scheduled command or a projection's handler that
/// died, or a view or projection that broke its declaration. The host goes
/// on; its embedder reads them with [`failures`](super::Host::failures).
/// See [the module's example](crate::host#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure(pub(crate) runtime::Failure);

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for Failure {}

/// Why a host's operation failed: what the domain refused, typed `R` (a
/// command's, a query's, a read's or a saga's rejection), or what went wrong
/// in the host. An operation that nothing refuses fails with `HostError`,
/// whose `R` is [`Infallible`]: no `Rejected` arm is needed to match it.
/// See [the module's example](crate::host#examples).
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum HostError<R = Infallible> {
    /// What decides the command, answers the query, judges the read or runs
    /// the saga refused it.
    Rejected(R),
    /// Nothing in the model is what the operation names (upstream's
    /// `DefinitionError`, a die).
    NotInModel(NotInModel),
    /// A defect: a handler died, recorded an event its aggregate does not
    /// store, answered a value of another type, or broke an invariant the
    /// host enforces.
    Defect(Defect),
    /// A host callback's fault, which halted the host.
    Faulted(Fault),
    /// The model's handlers refuse it as the host is built: a projection a
    /// rewrite reaches does not follow its rewrites (upstream's
    /// `MissingRewriteHandler`).
    Refused(DefinitionError),
    /// The caller named an id another command was accepted under: it was not
    /// applied (upstream's `CommandIdReused`).
    CommandIdReused(CommandIdReused),
    /// The state a rewrite would leave breaks one of its aggregate's
    /// invariants: nothing changed.
    InvariantBroken(InvariantBroken),
    /// Folding a compaction's roll-up does not give the instance's state
    /// back: nothing changed.
    Lossy(CompactionLossy),
    /// A scheduled command was not cancelled.
    Unscheduled(UnscheduleError),
    /// The saga run died with a defect.
    Died(Defect),
    /// The saga run was interrupted.
    Interrupted,
    /// Settling, it kept running: a policy or a saga loops.
    DidNotSettle,
    /// An adapter's call, in the middle of a unit, settled the host again:
    /// units never run inside one another.
    Reentered,
    /// The clock was set earlier than it is: it only moves forward.
    ClockMovedBack {
        /// The time on the clock.
        now: Timestamp,
        /// The earlier time it was set to.
        at: Timestamp,
    },
    /// No run under a rewrite receipt's id ran on its instance (upstream's
    /// `rewritten` timing out with `ConsistencyTimeout`).
    NeverRan {
        /// The stream of the instance the receipt names.
        stream: StreamRef,
        /// The receipt's id.
        rewrite_id: String,
    },
    /// A view or a projection failed taking a rewrite's revisions: they never
    /// will be, as revisions are taken as the rewrite runs.
    Untaken {
        /// The stream of the instance the rewrite ran on.
        stream: StreamRef,
        /// The id the rewrite ran under.
        rewrite_id: String,
        /// What each view or projection failed with.
        failures: Vec<Failure>,
    },
}

impl<R> HostError<R> {
    pub(crate) fn or_rejected<S>(self, f: impl FnOnce(R) -> HostError<S>) -> HostError<S> {
        match self {
            HostError::Rejected(rejection) => f(rejection),
            HostError::NotInModel(why) => HostError::NotInModel(why),
            HostError::Defect(defect) => HostError::Defect(defect),
            HostError::Faulted(fault) => HostError::Faulted(fault),
            HostError::Refused(error) => HostError::Refused(error),
            HostError::CommandIdReused(reused) => HostError::CommandIdReused(reused),
            HostError::InvariantBroken(broken) => HostError::InvariantBroken(broken),
            HostError::Lossy(lossy) => HostError::Lossy(lossy),
            HostError::Unscheduled(error) => HostError::Unscheduled(error),
            HostError::Died(defect) => HostError::Died(defect),
            HostError::Interrupted => HostError::Interrupted,
            HostError::DidNotSettle => HostError::DidNotSettle,
            HostError::Reentered => HostError::Reentered,
            HostError::ClockMovedBack { now, at } => HostError::ClockMovedBack { now, at },
            HostError::NeverRan { stream, rewrite_id } => {
                HostError::NeverRan { stream, rewrite_id }
            }
            HostError::Untaken { stream, rewrite_id, failures } => {
                HostError::Untaken { stream, rewrite_id, failures }
            }
        }
    }
}

impl<R: fmt::Debug> fmt::Display for HostError<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HostError::Rejected(rejection) => write!(f, "rejected with {rejection:?}"),
            HostError::NotInModel(why) => why.fmt(f),
            HostError::Defect(defect) => defect.fmt(f),
            HostError::Faulted(fault) => fault.halting().fmt(f),
            HostError::Refused(error) => error.fmt(f),
            HostError::CommandIdReused(reused) => reused.fmt(f),
            HostError::InvariantBroken(broken) => broken.fmt(f),
            HostError::Lossy(lossy) => lossy.fmt(f),
            HostError::Unscheduled(error) => error.fmt(f),
            HostError::Died(defect) => write!(f, "the run died: {defect}"),
            HostError::Interrupted => f.write_str("the run was interrupted"),
            HostError::DidNotSettle => Unsettled::DidNotSettle.fmt(f),
            HostError::Reentered => f.write_str(
                "the host was settled from inside its own settle (by an adapter's call?)",
            ),
            HostError::ClockMovedBack { now, at } => {
                write!(f, "the clock cannot move back, from {} to {}", now.to_iso(), at.to_iso())
            }
            HostError::NeverRan { stream, rewrite_id } => {
                write!(f, "no rewrite ran on {stream} under the id {rewrite_id}")
            }
            HostError::Untaken { stream, rewrite_id, failures } => {
                write!(f, "the rewrite {rewrite_id} of {stream} was not taken:")?;
                failures.iter().try_for_each(|failure| write!(f, " {failure}."))
            }
        }
    }
}

impl<R: fmt::Debug> std::error::Error for HostError<R> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            HostError::NotInModel(err) => Some(err),
            HostError::Defect(err) | HostError::Died(err) => Some(err),
            HostError::Faulted(err) => Some(err),
            HostError::Refused(err) => Some(err),
            HostError::CommandIdReused(err) => Some(err),
            HostError::InvariantBroken(err) => Some(err),
            HostError::Lossy(err) => Some(err),
            HostError::Unscheduled(err) => Some(err),
            HostError::Rejected(_)
            | HostError::Interrupted
            | HostError::DidNotSettle
            | HostError::Reentered
            | HostError::ClockMovedBack { .. }
            | HostError::NeverRan { .. }
            | HostError::Untaken { .. } => None,
        }
    }
}

impl Unbuilt {
    pub(crate) fn host<R>(self) -> HostError<R> {
        match self {
            Unbuilt::Faulted(fault) => HostError::Faulted(fault),
            Unbuilt::Refused(error) => HostError::Refused(error),
        }
    }
}

impl Unsettled {
    pub(crate) fn host<R>(self) -> HostError<R> {
        match self {
            Unsettled::Faulted(fault) => HostError::Faulted(fault),
            Unsettled::DidNotSettle => HostError::DidNotSettle,
        }
    }
}
