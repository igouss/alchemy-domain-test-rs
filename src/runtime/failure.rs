//! How a run of the model fails: a policy's or a projection's delivery that
//! failed, and why a run stopped short of settling.

use crate::dynamic::{Fault, Name};
use crate::message::Defect;
use crate::vault::Unsealed;
use std::fmt;

/// A failure of a delivery to a policy or a projection, which fails the story.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Failure {
    /// A task (a policy's reaction, a scheduled command) or a projection's
    /// handler died: its label, and the defect.
    Died { task: String, defect: Defect },
    /// A task (a policy's reaction) ended interrupted: it waited for a saga
    /// run that was interrupted. Its label.
    Interrupted { task: String },
    /// A view emitted an event it does not declare (upstream's `DefinitionError`).
    UndeclaredEmit { view: Name, event: String },
    /// A view emitted an event that holds a value still plain (upstream's
    /// `Unsealed`, as its Kernel stores the event).
    UnsealedEmit(Unsealed),
    /// A projection's handler appended (or replaced with) an event that
    /// holds a value still plain (upstream's `Unsealed`): the handler's
    /// label, and the defect.
    UnsealedAppend { task: String, unsealed: Unsealed },
    /// A projection's handler appended to a stream it does not write
    /// (upstream's `ForeignAppend`): the handler's label, and the stream.
    ForeignAppend { task: String, stream: Name },
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::Died { task, defect } => write!(f, "{task} died: {defect}"),
            Failure::Interrupted { task } => write!(f, "{task} was interrupted"),
            Failure::UndeclaredEmit { view, event } => write!(
                f,
                "DefinitionError: {view} emitted '{event}', which it does not declare in events"
            ),
            Failure::UnsealedEmit(unsealed) => unsealed.fmt(f),
            Failure::UnsealedAppend { task, unsealed } => write!(f, "{task} died: {unsealed}"),
            Failure::ForeignAppend { task, stream } => write!(
                f,
                "{task} died: Only the projection that lists {stream} in `writes` may append to it, with the input it is handling"
            ),
        }
    }
}

/// Why a run stopped short of idle.
#[derive(Clone, Debug)]
pub(crate) enum Halted {
    /// A host callback's fault halted it.
    Faulted(Fault),
    /// It kept running: a policy or a saga loops.
    DidNotSettle,
}

/// Why a run of the model did not settle.
#[derive(Clone, Debug)]
pub(crate) enum RuntimeFailure {
    /// A host callback's fault halted it.
    Faulted(Fault),
    /// A policy or a projection failed: the first failure.
    Failed(Failure),
    /// It kept running: a policy or a saga loops.
    DidNotSettle,
}

impl fmt::Display for RuntimeFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RuntimeFailure::Faulted(fault) => write!(f, "a host callback failed: {fault}"),
            RuntimeFailure::Failed(failure) => {
                write!(f, "a policy or projection failed: {failure}")
            }
            RuntimeFailure::DidNotSettle => {
                f.write_str("the domain did not settle (a policy or a saga is looping?)")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Failure, RuntimeFailure};
    use crate::dynamic::Fault;

    #[test]
    fn failures_read_as_before() {
        let died = Failure::Died {
            task: "policy Review ← Opened (Account/a#1)".into(),
            defect: "the store is down".into(),
        };
        assert_eq!(
            [
                RuntimeFailure::Failed(died).to_string(),
                RuntimeFailure::Failed(Failure::UndeclaredEmit {
                    view: "LargeMovements".into(),
                    event: "Flagged".into(),
                })
                .to_string(),
                RuntimeFailure::Failed(Failure::ForeignAppend {
                    task: "projection Forger ← Opened (Account/a#1)".into(),
                    stream: "AccountCard".into(),
                })
                .to_string(),
                RuntimeFailure::Faulted(Fault::new("decide threw")).to_string(),
                RuntimeFailure::DidNotSettle.to_string(),
            ],
            [
                "a policy or projection failed: policy Review ← Opened (Account/a#1) died: the store is down",
                "a policy or projection failed: DefinitionError: LargeMovements emitted 'Flagged', which it does not declare in events",
                "a policy or projection failed: projection Forger ← Opened (Account/a#1) died: Only the projection that lists AccountCard in `writes` may append to it, with the input it is handling",
                "a host callback failed: decide threw",
                "the domain did not settle (a policy or a saga is looping?)",
            ]
        );
    }
}
