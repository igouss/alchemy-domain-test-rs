//! What a sequence did, kept as it was done, and the spec that does it
//! again: a counterexample to paste and run.

use crate::driver::CommandRef;
use crate::dynamic::{ClockAt, Val};
use crate::message::Exit;
use crate::spec::dyn_spec::DynSpec;
use crate::spec::step::{Expecting, QueryStep, SpecStep};
use crate::story::{Check, QueryExpect, answered, checked};
use crate::time::Timestamp;
use std::rc::Rc;

use super::Probed;

/// One thing a sequence did.
pub(super) enum Did {
    /// The clock moved to this time, on the system and on its reference.
    Clock(Timestamp),
    /// A command sent, and what the system answered, and the reference
    /// while it was compared with.
    Sent {
        command: CommandRef,
        value: Val,
        system: Exit<Val, Val>,
        reference: Option<Exit<Val, Val>>,
    },
}

/// Whose answers a counterexample asserts: the system's (it shows what the
/// system did), or the reference's (it shows what the system should do).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Side {
    System,
    Reference,
}

/// The spec that provides what was provided, does what `trace` did,
/// asserting `side`'s answers, and ends with `ending`.
pub(super) fn spec_of(
    provided: &DynSpec,
    trace: &[Did],
    side: Side,
    ending: impl IntoIterator<Item = SpecStep>,
) -> DynSpec {
    let steps = trace
        .iter()
        .flat_map(|did| match did {
            Did::Clock(at) => vec![SpecStep::Clock {
                at: ClockAt::At(*at),
            }],
            Did::Sent {
                command,
                value,
                system,
                reference,
            } => {
                let answer = match (side, reference) {
                    (Side::Reference, Some(reference)) => reference,
                    _ => system,
                };
                sent(command, value, answer)
            }
        })
        .chain(ending);
    steps.fold(provided.clone(), DynSpec::step)
}

/// A command sent, and what it answered: `.when(c).replied(r)`,
/// `.when(c).rejected(r)`, or `.when(c)` for one that dies.
pub(super) fn sent(command: &CommandRef, value: &Val, answer: &Exit<Val, Val>) -> Vec<SpecStep> {
    let when = SpecStep::When {
        command: command.clone(),
        value: value.clone(),
    };
    match answer {
        Exit::Success(reply) => vec![
            when,
            SpecStep::Replied {
                reply: reply.clone(),
            },
        ],
        Exit::Failure(rejection) => vec![
            when,
            SpecStep::Rejected {
                rejection: rejection.clone(),
            },
        ],
        Exit::Die(_) => vec![when],
    }
}

/// A probe query, expecting `answer`: its value, or its rejection. One
/// that died expects nothing of what it would answer.
pub(super) fn asked(probe: &Probed, answer: &Exit<Val, Val>) -> Vec<SpecStep> {
    let step = |expecting, (shown, expect)| {
        SpecStep::Query(Rc::new(QueryStep {
            query: probe.query.clone(),
            input: probe.input.clone(),
            page: probe.page.clone(),
            expecting,
            shown,
            expect,
        }))
    };
    match answer {
        Exit::Success(value) => {
            let check = Check::equals(value.clone());
            vec![step(Expecting::Answer(check.clone()), answered(check))]
        }
        Exit::Failure(rejection) => vec![
            step(Expecting::Rejection, (None, QueryExpect::Rejection)),
            SpecStep::Rejected {
                rejection: rejection.clone(),
            },
        ],
        Exit::Die(_) => unasserted(probe),
    }
}

/// A probe query, expecting nothing of its answer: what is being asked
/// when the driver panics.
pub(super) fn unasserted(probe: &Probed) -> Vec<SpecStep> {
    vec![SpecStep::Query(Rc::new(QueryStep {
        query: probe.query.clone(),
        input: probe.input.clone(),
        page: probe.page.clone(),
        expecting: Expecting::Holds,
        shown: None,
        expect: checked(|_| Ok(())),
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
