//! What a sequence of a model's verification did, and the steps of a
//! story that do it again.

use crate::dynamic::{Name, Val};
use crate::runtime::Moment;
use crate::story::{ScriptStep, Sending};

use super::{ModelProperty, Stopped};

impl Stopped {
    /// What every model keeps, broken by the sequence that did `trace`.
    pub(super) fn new(
        property: ModelProperty,
        detail: impl Into<String>,
        trace: &[Did],
    ) -> Stopped {
        Stopped {
            property,
            detail: detail.into(),
            story: steps(trace),
        }
    }
}

/// The steps of a story that do what a sequence did.
pub(super) fn steps(trace: &[Did]) -> Vec<ScriptStep> {
    trace.iter().flat_map(Did::as_steps).collect()
}

/// What a sequence did, kept as it was done: only a sequence that breaks a rule is printed.
#[derive(Clone)]
pub(super) enum Did {
    /// A command, and the rejection it was refused with, if it was.
    Sent(Sending, Option<Val>),
    /// A call to a stubbed operation, and the answer it was given.
    Answered {
        operation: Name,
        args: Val,
        answer: Result<Val, Val>,
    },
    Clock(Moment),
    /// The model's code panicked: while the command was being sent, if one was.
    Died {
        sending: Option<Sending>,
        defect: String,
    },
}

impl Did {
    /// The steps of a story that do the same.
    fn as_steps(&self) -> Vec<ScriptStep> {
        let shown = |value: &dyn std::fmt::Debug| format!("{value:?}");
        match self {
            Did::Sent(command, None) => vec![ScriptStep::When(shown(command))],
            Did::Sent(command, Some(rejection)) => vec![ScriptStep::Rejected {
                command: shown(command),
                rejection: shown(rejection),
            }],
            Did::Answered {
                operation,
                args,
                answer,
            } => vec![
                ScriptStep::Call {
                    operation: operation.to_string(),
                    args: shown(args),
                },
                ScriptStep::Answer {
                    operation: operation.to_string(),
                    answer: answer
                        .as_ref()
                        .map(|value| shown(value))
                        .map_err(|error| shown(error)),
                },
            ],
            Did::Clock(at) => vec![ScriptStep::Clock((*at).into())],
            Did::Died { sending, defect } => vec![ScriptStep::Died {
                command: sending.as_ref().map(|command| shown(command)),
                defect: defect.clone(),
            }],
        }
    }
}
