//! What a sequence of a model's verification did, and the steps of a
//! story that do it again.

use crate::dynamic::{Name, Val};
use crate::spec::render;
use crate::story::Sending;
use crate::time::Timestamp;
use std::rc::Rc;

use super::Stopped;

impl Stopped {
    /// What every model keeps, broken by the sequence that did `trace`.
    pub(super) fn new(property: &'static str, detail: impl Into<String>, trace: &[Did]) -> Stopped {
        Stopped {
            property,
            detail: detail.into(),
            story: steps(trace),
        }
    }
}

/// The steps of a story that do what a sequence did.
pub(super) fn steps(trace: &[Did]) -> Vec<String> {
    trace.iter().flat_map(Did::as_steps).collect()
}

/// What a sequence did, kept as it was done: only a sequence that breaks a rule is printed.
#[derive(Clone)]
pub(super) enum Did {
    /// A command, and the rejection it was refused with, if it was.
    Sent(Sending, Option<Val>),
    /// A call's operation and arguments, and the answer it was given, as a step.
    Answered(Name, Val, Rc<str>),
    Clock(i64),
    /// The model's code panicked: while the command was being sent, if one was.
    Died {
        sending: Option<Sending>,
        defect: String,
    },
}

impl Did {
    /// The steps of a story that do the same.
    fn as_steps(&self) -> Vec<String> {
        match self {
            Did::Sent(command, None) => vec![format!(".when({command:?})")],
            Did::Sent(command, Some(rejection)) => {
                vec![format!(".when({command:?})  // rejected: {rejection:?}")]
            }
            Did::Answered(operation, args, answer) => vec![
                format!(".call::<{operation}>(|op| *op == {args:?})"),
                answer.to_string(),
            ],
            Did::Clock(at) => vec![render::clock_step(Timestamp::from_millis(*at))],
            Did::Died { sending, defect } => {
                let mut lines = defect.lines();
                let first = lines.next().unwrap_or_default();
                let died = match sending {
                    Some(command) => format!(".when({command:?})  // dies: {first}"),
                    None => format!("// dies: {first}"),
                };
                std::iter::once(died)
                    .chain(lines.map(|line| format!("//   {line}")))
                    .collect()
            }
        }
    }
}
