//! What a sequence did, kept as it was done, and the story that does it
//! again: a counterexample to paste and run.

use crate::dynamic::{Key, Val};
use crate::message::Exit;
use crate::story::{
    Check, DynStory, Expecting, QueryExpect, QueryStep, Sending, Step, answered, checked,
};
use crate::time::ClockAt;
use crate::time::Timestamp;
use std::rc::Rc;

use super::Probed;

/// One thing a sequence did.
pub(super) enum Did {
    /// The clock moved to this time, on the system and on its reference.
    Clock(Timestamp),
    /// A value provided from now on, by the step that provides it.
    Provided(Step),
    /// A command sent, and what the system answered, and the reference
    /// while it was compared with.
    Sent { command: Key, value: Val, system: Exit<Val, Val>, reference: Option<Exit<Val, Val>> },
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
pub(super) fn provided(trace: &mut Vec<Did>, step: Step) {
    if let Some(last) = trace.iter().rposition(|did| !matches!(did, Did::Clock(_)))
        && matches!(trace[last], Did::Provided(_))
    {
        trace.remove(last);
    }
    trace.push(Did::Provided(step));
}

/// The story that does what `trace` did, asserting `side`'s answers, and
/// ends with `ending`.
pub(super) fn story_of(
    trace: &[Did],
    side: Side,
    ending: impl IntoIterator<Item = Step>,
) -> DynStory {
    let steps = trace
        .iter()
        .flat_map(|did| match did {
            Did::Clock(at) => vec![Step::Clock { at: ClockAt::At(*at) }],
            Did::Provided(step) => vec![step.clone()],
            Did::Sent { command, value, system, reference } => {
                let answer = match (side, reference) {
                    (Side::Reference, Some(reference)) => reference,
                    _ => system,
                };
                sent(command, value, answer)
            }
        })
        .chain(ending);
    steps.fold(DynStory::black_box(), DynStory::step)
}

/// A command sent, and what it answered: `.when(c).replied(r)`,
/// `.when(c).rejected(r)`, or `.when(c)` for one that dies.
pub(super) fn sent(command: &Key, value: &Val, answer: &Exit<Val, Val>) -> Vec<Step> {
    let when = Step::When {
        command: Sending { key: command.clone(), command: value.clone() },
        command_id: None,
        carried: None,
    };
    match answer {
        Exit::Success(reply) => vec![when, Step::Replied { reply: reply.clone() }],
        Exit::Failure(rejection) => vec![when, Step::Rejected { rejection: rejection.clone() }],
        Exit::Die(_) => vec![when],
    }
}

/// A probe query, expecting `answer`: its value, or its rejection. One
/// that died expects nothing of what it would answer.
pub(super) fn asked(probe: &Probed, answer: &Exit<Val, Val>) -> Vec<Step> {
    let step = |expecting, (shown, expect)| {
        Step::Query(Rc::new(QueryStep {
            query: probe.query.clone(),
            input: probe.input.clone(),
            page: probe.page.clone(),
            expecting,
            shown,
            expect,
            carried: None,
        }))
    };
    match answer {
        Exit::Success(value) => {
            let check = Check::equals(value.clone());
            vec![step(Expecting::Answer(check.clone()), answered(check))]
        }
        Exit::Failure(rejection) => vec![
            step(Expecting::Rejection, (None, QueryExpect::Rejection)),
            Step::Rejected { rejection: rejection.clone() },
        ],
        Exit::Die(_) => unasserted(probe),
    }
}

/// A probe query, expecting nothing of its answer: what is being asked
/// when the driver panics.
pub(super) fn unasserted(probe: &Probed) -> Vec<Step> {
    vec![Step::Query(Rc::new(QueryStep {
        query: probe.query.clone(),
        input: probe.input.clone(),
        page: probe.page.clone(),
        expecting: Expecting::Holds,
        shown: None,
        expect: checked(|_| Ok(())),
        carried: None,
    }))]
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
