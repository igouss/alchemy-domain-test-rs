use crate::Defect;
use crate::block::Name;
use crate::definition::DefinitionError;
use crate::dynamic::Fault;
use crate::vault::Unsealed;
use std::fmt;

/// A failure of a delivery to a policy or a projection, which fails the story.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    /// A task (a policy's reaction, a scheduled command) or a projection's handler died.
    Died { task: String, defect: Defect },
    /// A task (a policy's reaction) ended interrupted: it waited for a saga run that was
    /// interrupted.
    Interrupted { task: String },
    /// A view emitted an event it does not declare (upstream's `DefinitionError`).
    UndeclaredEmit { view: Name, event: String },
    /// A view emitted an event that holds a value still plain (upstream's
    /// `Unsealed`, as its Kernel stores the event).
    UnsealedEmit(Unsealed),
    /// A projection's handler appended (or replaced with) an event that holds a value still plain
    /// (upstream's `Unsealed`).
    UnsealedAppend { task: String, unsealed: Unsealed },
    /// A projection's handler appended to a stream it does not write (upstream's `ForeignAppend`).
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

#[derive(Clone, Debug)]
pub(crate) enum Unbuilt {
    Faulted(Fault),
    /// The handlers refuse the model: a projection a rewrite of it reaches
    /// does not follow its rewrites (upstream's `MissingRewriteHandler`, as
    /// its model's Layer is built).
    Refused(DefinitionError),
}

impl From<Fault> for Unbuilt {
    fn from(fault: Fault) -> Unbuilt {
        Unbuilt::Faulted(fault)
    }
}

impl fmt::Display for Unbuilt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unbuilt::Faulted(fault) => fault.halting().fmt(f),
            Unbuilt::Refused(error) => error.fmt(f),
        }
    }
}

/// Why a run stopped short of idle.
#[derive(Clone, Debug)]
pub(crate) enum Unsettled {
    /// A host callback's fault halted it.
    Faulted(Fault),
    /// It kept running: a policy or a saga loops.
    DidNotSettle,
}

impl fmt::Display for Unsettled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unsettled::Faulted(fault) => fault.halting().fmt(f),
            Unsettled::DidNotSettle => {
                f.write_str("the domain did not settle (a policy or a saga is looping?)")
            }
        }
    }
}

/// Why a run of the model did not settle.
#[derive(Clone, Debug)]
pub(crate) enum RuntimeFailure {
    Halted(Unsettled),
    /// A policy or a projection failed: the first failure.
    Failed(Failure),
}

impl fmt::Display for RuntimeFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RuntimeFailure::Halted(halted) => halted.fmt(f),
            RuntimeFailure::Failed(failure) => {
                write!(f, "a policy or projection failed: {failure}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Failure, RuntimeFailure, Unsettled};
    use crate::dynamic::Fault;

    #[test]
    fn each_runtime_failure_names_what_failed() {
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
                RuntimeFailure::Halted(Unsettled::Faulted(Fault::new("decide threw"))).to_string(),
                RuntimeFailure::Halted(Unsettled::DidNotSettle).to_string(),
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
