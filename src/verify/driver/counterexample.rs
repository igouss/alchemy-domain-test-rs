//! What a sequence did, kept as it was done, and the story that does it
//! again: a counterexample to paste and run.

use crate::Exit;
use crate::Timestamp;
use crate::dynamic::Val;
use crate::story::{Expects, ScriptStep, WrittenValue};

use super::Probed;

pub(super) enum Did {
    /// The clock moved to this time, on the system and on its reference.
    Clock(Timestamp),
    /// A value provided from now on, by the step that provides it.
    Provided(ScriptStep),
    /// A command sent, and what the system answered, and the reference
    /// while it was compared with.
    Sent { command: Val, system: Exit<Val, Val>, reference: Option<Exit<Val, Val>> },
}

/// Whose answers a counterexample asserts: the system's (it shows what the
/// system did), or the reference's (it shows what the system should do).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Side {
    System,
    Reference,
}

/// Provide the values `step` provides from now on. A provide before it
/// that no step was sent or asked with since is dropped: a story's
/// `provide` replaces it.
pub(super) fn provided(trace: &mut Vec<Did>, step: ScriptStep) {
    if let Some(last) = trace.iter().rposition(|did| !matches!(did, Did::Clock(_)))
        && matches!(trace[last], Did::Provided(_))
    {
        trace.remove(last);
    }
    trace.push(Did::Provided(step));
}

pub(super) fn story_of(trace: &[Did], side: Side, ending: Vec<ScriptStep>) -> Vec<ScriptStep> {
    let steps = trace.iter().flat_map(|did| match did {
        Did::Clock(at) => vec![ScriptStep::Clock(*at)],
        Did::Provided(step) => vec![step.clone()],
        Did::Sent { command, system, reference } => {
            let answer = match (side, reference) {
                (Side::Reference, Some(reference)) => reference,
                _ => system,
            };
            sent(command, answer)
        }
    });
    steps.chain(ending).collect()
}

pub(super) fn sent(command: &Val, answer: &Exit<Val, Val>) -> Vec<ScriptStep> {
    let command = command.code().to_string();
    match answer {
        Exit::Success(reply) => {
            vec![ScriptStep::When(command), ScriptStep::Replied(reply.code().to_string())]
        }
        Exit::Failure(rejection) => {
            vec![ScriptStep::Rejected { command, rejection: rejection.code().to_string() }]
        }
        Exit::Die(_) => vec![ScriptStep::When(command)],
    }
}

pub(super) fn asked(probe: &Probed, answer: &Exit<Val, Val>) -> Vec<ScriptStep> {
    match answer {
        Exit::Success(value) => vec![query(
            probe,
            Expects::Answer {
                page: probe.page.clone(),
                expected: WrittenValue::Code(value.code().to_string()),
            },
        )],
        Exit::Failure(rejection) => vec![
            query(probe, Expects::Rejection { page: probe.page.clone() }),
            ScriptStep::Rejection(rejection.code().to_string()),
        ],
        Exit::Die(_) => unasserted(probe),
    }
}

/// A probe query, expecting nothing of its answer: what is being asked
/// when the driver panics.
pub(super) fn unasserted(probe: &Probed) -> Vec<ScriptStep> {
    vec![query(probe, Expects::Holds { page: probe.page.clone() })]
}

fn query(probe: &Probed, expects: Expects) -> ScriptStep {
    ScriptStep::Query {
        query: probe.query.name().to_string(),
        input: probe.input.code().to_string(),
        expects,
    }
}

pub(super) fn said(answer: &Exit<Val, Val>, verb: &str) -> String {
    match answer {
        Exit::Success(value) => format!("{verb} {}", value.code()),
        Exit::Failure(rejection) => format!("rejected {}", rejection.code()),
        Exit::Die(defect) => format!("died: {defect}"),
    }
}

/// A death is never the same as anything.
pub(super) fn same(one: &Exit<Val, Val>, other: &Exit<Val, Val>) -> bool {
    match (one, other) {
        (Exit::Success(one), Exit::Success(other)) | (Exit::Failure(one), Exit::Failure(other)) => {
            one == other
        }
        _ => false,
    }
}
