//! One obligation of one command: explore every path from a state the
//! invariants allow, and what it found.

use crate::explore::{self, End};
use alchemy_domain_test::aggregate::{Aggregate, Command, Cx, Envelope, Handles, Taken};
use alchemy_domain_test::context::{Context as Declared, SymbolicContext};
use alchemy_domain_test::model::Services;
use alchemy_domain_test::symbolic::{Int, Str, Symbolic, assume};
use alchemy_domain_test::time::Timestamp;
use std::cell::Cell;

use super::confirm::{Confirmed, confirm};
use super::{Context, Explored, LATEST, Plan, Rule, checked, contexts};

/// How a path through the obligation ended.
enum Out {
    /// A state the invariants refuse: not one the proof is about.
    Pruned,
    Rejected,
    Recorded {
        events: usize,
        holds: bool,
    },
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    /// Building the state and assuming the invariants on it.
    Assuming,
    /// Deciding and evolving.
    Deciding,
    /// Checking the rule on the state after: a rule that panics is broken.
    Checking,
}

/// The services a command is sent with: a fresh value of each request context it declares.
pub(super) fn services(contexts: &[Context]) -> Services {
    contexts.iter().fold(Services::default(), |services, context| context.fresh(services))
}

/// The time the command is handled at, as upstream's prover stamps it: a
/// fresh time on each path, any from the Unix epoch to `LATEST`. `decide`
/// reads it as `cx.now()`, and `evolve` as each event's `envelope.at()`.
/// It is made first, so that its bounds are two decisions an obligation takes
/// once, not on every path.
pub(crate) fn clock() -> Timestamp {
    let now = Timestamp::from_int(Int::fresh("now"));
    assume(Timestamp::from_millis(0) <= now && now <= LATEST);
    now
}

/// How the command was sent, as upstream's prover has it: under any id, to
/// the instance at any version from 0. `decide` reads them as
/// `cx.command_id()` and `cx.version()`. Made after the command, on every
/// path, so that a path's model builds them again in that order.
pub(crate) fn sent() -> (Str, Int) {
    let command_id = Str::fresh("commandId");
    let version = Int::fresh("version");
    assume(version >= Int::ZERO);
    (command_id, version)
}

/// What `decide` sees: the clock, how the command was sent, and the services.
pub(crate) fn decide_cx(
    now: Timestamp,
    (command_id, version): (Str, Int),
    services: &Services,
) -> Cx<'_> {
    Cx::new(now, command_id, services).at_version(version)
}

/// What a command's `decide` sees: the same, with the request contexts `X`
/// it declares, which `services` holds.
pub(super) fn declared_cx<X: Declared>(
    now: Timestamp,
    sent: (Str, Int),
    services: &Services,
) -> Cx<'_, X> {
    decide_cx(now, sent, services).declaring().unwrap_or_else(|missing| {
        explore::unsupported(format!("the request context {} was not made", missing.name), None)
    })
}

/// Fold the events into the state, each with the envelope a proof gives it,
/// committed at `now`.
pub(super) fn evolve_all<A: Aggregate>(
    state: A::State,
    events: &[A::Event],
    now: Timestamp,
) -> A::State {
    let stream = format!("{}/proof", A::NAME);
    events.iter().enumerate().fold(state, |state, (i, event)| {
        A::evolve(
            state,
            event,
            &Envelope::new("proof", &stream, i as u64 + 1, now, "proof", "proof"),
        )
    })
}

pub(super) fn explore_command<A, C>(plan: &Plan<'_, A>, rule: Rule<'_, A>) -> Explored
where
    A: Handles<C>,
    A::State: Symbolic,
    C: Command + Symbolic,
    C::Context: SymbolicContext,
{
    let declared = contexts::<C::Context>();
    let phase = Cell::new(Phase::Assuming);
    let body = || {
        phase.set(Phase::Assuming);
        let now = clock();
        let state = A::State::fresh("state");
        if !plan.invariants.iter().all(|invariant| (invariant.holds)(&state)) {
            return Out::Pruned;
        }
        phase.set(Phase::Deciding);
        let command = C::fresh("command");
        let sent = sent();
        let services = services(&declared);
        match A::decide(&state, &command, &declared_cx(now, sent, &services)) {
            Err(_) => Out::Rejected,
            Ok(events) => {
                let after = evolve_all::<A>(state.clone(), &events, now);
                phase.set(Phase::Checking);
                let taken = Taken { command: &command, events: &events, services: &services };
                Out::Recorded {
                    events: events.len(),
                    // A step that records nothing changes nothing: as upstream's, no rule is held to it.
                    holds: events.is_empty() || checked(|| rule.holds(&state, &after, &taken)),
                }
            }
        }
    };
    let mut explored = Explored::default();
    let mut any_accepted = false;
    let summary = explore::explore(plan.limits, body, |end, finished| match end {
        End::Returned(Out::Pruned | Out::Rejected) => true,
        End::Returned(Out::Recorded { events, holds }) => {
            any_accepted |= events > 0;
            if holds {
                return true;
            }
            match confirm::<A, C>(plan, rule, finished) {
                Ok(Confirmed::Broken(counterexample, action)) => {
                    explored.violated = Some(counterexample);
                    explored.counterexample = Some(action);
                    false
                }
                Ok(other) => {
                    explored.unconfirmed.get_or_insert(format!(
                        "the solver found inputs, but the real code {}",
                        other.describe()
                    ));
                    true
                }
                Err(reason) => {
                    explored.unknown.get_or_insert(reason);
                    true
                }
            }
        }
        End::Died(defect) => {
            // A state on which an invariant panics is not one the invariants
            // allow: it is left out. A rule that panics after the command is
            // broken, and `checked` turned that into a `false` already.
            if phase.get() != Phase::Assuming
                && matches!(rule, Rule::None)
                && explored.death.is_none()
            {
                match confirm::<A, C>(plan, rule, finished) {
                    Ok(Confirmed::Died(death)) => explored.death = Some(death),
                    Ok(other) => {
                        explored.unknown.get_or_insert(format!(
                            "a path dies with \"{defect}\", and the real code {}",
                            other.describe()
                        ));
                    }
                    Err(reason) => {
                        explored.unknown.get_or_insert(reason);
                    }
                }
            }
            true
        }
        End::NotTranslated(unsupported) => {
            explored.not_translated.get_or_insert(unsupported);
            true
        }
    });
    let complete = summary.incomplete.is_none() && summary.misread.is_none();
    explored.accepted = if any_accepted {
        Some(true)
    } else if complete && explored.not_translated.is_none() && explored.unknown.is_none() {
        Some(false)
    } else {
        None
    };
    explored.summary = summary;
    explored
}
