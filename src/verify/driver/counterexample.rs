//! What a sequence did, kept as it was done, and the story that does it
//! again: a counterexample to paste and run.

use crate::dynamic::Val;
use crate::message::Exit;
use crate::story::{Expects, ScriptStep};
use crate::time::Timestamp;

use super::Probed;

/// One thing a sequence did.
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

/// The steps of the story that does what `trace` did, asserting `side`'s
/// answers, and ends with `ending`.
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

/// A command sent, and what it answered: `.when(c).replied(r)`,
/// `.when(c).rejected(r)`, or `.when(c)` for one that dies.
pub(super) fn sent(command: &Val, answer: &Exit<Val, Val>) -> Vec<ScriptStep> {
    let command = format!("{command:?}");
    match answer {
        Exit::Success(reply) => {
            vec![ScriptStep::When(command), ScriptStep::Replied(format!("{reply:?}"))]
        }
        Exit::Failure(rejection) => {
            vec![ScriptStep::Rejected { command, rejection: format!("{rejection:?}") }]
        }
        Exit::Die(_) => vec![ScriptStep::When(command)],
    }
}

/// A probe query, expecting `answer`: its value, or its rejection. One
/// that died expects nothing of what it would answer.
pub(super) fn asked(probe: &Probed, answer: &Exit<Val, Val>) -> Vec<ScriptStep> {
    match answer {
        Exit::Success(value) => vec![query(probe, Expects::Answer(Some(format!("{value:?}"))))],
        Exit::Failure(rejection) => {
            vec![query(probe, Expects::Rejection), ScriptStep::Rejection(format!("{rejection:?}"))]
        }
        Exit::Die(_) => unasserted(probe),
    }
}

/// A probe query, expecting nothing of its answer: what is being asked
/// when the driver panics.
pub(super) fn unasserted(probe: &Probed) -> Vec<ScriptStep> {
    vec![query(probe, Expects::Holds)]
}

/// The step that asks `probe`, expecting `expects`.
fn query(probe: &Probed, expects: Expects) -> ScriptStep {
    ScriptStep::Query {
        query: probe.query.name().to_string(),
        input: format!("{:?}", probe.input),
        page: probe.page.clone(),
        expects,
    }
}

/// An answer, as a report says it: `replied` (or `answered`) with a
/// value, `rejected` with one, or `died` with a defect.
pub(super) fn said(answer: &Exit<Val, Val>, verb: &str) -> String {
    match answer {
        Exit::Success(value) => format!("{verb} {value:?}"),
        Exit::Failure(rejection) => format!("rejected {rejection:?}"),
        Exit::Die(defect) => format!("died: {defect}"),
    }
}

/// Whether two answers are the same: both values, or both rejections,
/// equal. A death is never the same as anything.
pub(super) fn same(one: &Exit<Val, Val>, other: &Exit<Val, Val>) -> bool {
    match (one, other) {
        (Exit::Success(one), Exit::Success(other)) | (Exit::Failure(one), Exit::Failure(other)) => {
            one == other
        }
        _ => false,
    }
}
