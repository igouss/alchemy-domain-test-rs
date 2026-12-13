//! A counterexample confirmed: the model's values run concretely through
//! the same code, and the story that reproduces it.

use crate::Symbolic;
use crate::Timestamp;
use crate::act;
use crate::aggregate::Taken;
use crate::message::value::code;
use crate::model::Services;
use crate::prove::prover::explore::{self, Finished, NoModel};
use crate::prove::{ContextValue, Counterexample, Death};
use crate::story::ScriptStep;
use crate::verify::Action;
use crate::{Aggregate, Command, Handles, Message};
use std::fmt::{self, Write as _};

use super::command::{clock, decide_cx, evolve_all, sent};
use super::{Plan, Rule, ShownContexts, checked};
use crate::context::Context as _;
use crate::prove::prover::SymbolicContext;

enum Ran {
    Refused,
    Rejected,
    Kept,
    Broken,
}

/// What the real code did on the inputs a path's model gives.
pub(super) enum Confirmed {
    /// The rule is broken: what happened, and the command, for a search to send.
    Broken(Counterexample, Action),
    Died(Death),
    Kept,
    Rejected,
    Refused,
}

impl Confirmed {
    pub(super) fn describe(&self) -> &'static str {
        match self {
            Confirmed::Broken(..) => "breaks the rule",
            Confirmed::Died(_) => "dies",
            Confirmed::Kept => "keeps the rule on them",
            Confirmed::Rejected => "rejects the command on them",
            Confirmed::Refused => "finds a state the invariants refuse",
        }
    }
}

/// The steps of a story that send the command from the state at its time:
/// what a counterexample shows, to be made a story of once a history
/// reaches the state. The clock goes first, so the history runs at that
/// time too: a story's clock only moves forward. `then` is the events it
/// records, or the defect it dies with.
fn steps<A: Aggregate>(
    now: Timestamp,
    state: &str,
    command: &impl Message,
    target: &str,
    context: &[ContextValue],
    then: Result<&[A::Event], &str>,
) -> Vec<ScriptStep> {
    let mut steps = vec![ScriptStep::Clock(now), ScriptStep::FromState(state.to_string())];
    let values: Vec<String> = context.iter().map(|context| context.value.clone()).collect();
    steps.extend(ScriptStep::provide_all(&values));
    let command = code(command).to_string();
    match then {
        Ok(events) => steps.extend([
            ScriptStep::When(command),
            ScriptStep::Then {
                aggregate: A::NAME.to_string(),
                target: target.to_string(),
                events: events.iter().map(|event| code(event).to_string()).collect(),
            },
        ]),
        Err(defect) => {
            steps.push(ScriptStep::Died { command: Some(command), defect: defect.to_string() });
        }
    }
    steps
}

/// Why the real code was not run on a path's inputs: it has no values, or they could not be built
/// from them (the panic's message).
pub(super) enum Unconfirmed {
    NoModel(NoModel),
    NotBuilt(String),
}

impl fmt::Display for Unconfirmed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unconfirmed::NoModel(no_model) => no_model.fmt(f),
            Unconfirmed::NotBuilt(message) => {
                write!(f, "the inputs could not be built from the model: {message}")
            }
        }
    }
}

/// Build the path's inputs from its model, and run the real code on them,
/// concretely: no symbol is involved.
pub(super) fn confirm<A, C>(
    plan: &Plan<'_, A>,
    rule: Rule<'_, A>,
    finished: &Finished,
) -> Result<Confirmed, Unconfirmed>
where
    A: Handles<C>,
    A::State: Symbolic,
    C: Command + Symbolic,
    C::Context: SymbolicContext,
{
    let model = finished.model().map_err(Unconfirmed::NoModel)?;
    let (now, state, command, sent, target, (context, shown)) = explore::quietly(|| {
        finished.build(model, || {
            let now = clock();
            let state = A::State::fresh("state");
            let command = C::fresh("command");
            let sent = sent();
            let target = A::target(&command);
            let mut shown = ShownContexts::default();
            let context = C::Context::fresh(&mut shown);
            (now, state, command, sent, target, (context, shown.0))
        })
    })
    .map_err(|payload| Unconfirmed::NotBuilt(explore::message(&*payload)))?;
    let mut counterexample = Counterexample {
        state: code(&state).to_string(),
        command: code(&command).to_string(),
        context: shown,
        now: now.to_iso(),
        command_id: format!("{:?}", sent.0),
        version: sent.1.to_string(),
        events: String::new(),
        after: String::new(),
        steps: Vec::new(),
    };
    let ran = explore::quietly(|| {
        if !plan.invariants.iter().all(|invariant| checked(|| (invariant.holds)(&state))) {
            return Ran::Refused;
        }
        let services = context.provide(Services::default());
        let cx = decide_cx(now, sent.clone(), &services).with_context(context.refs());
        match A::decide(&state, &command, &cx) {
            Err(_) => Ran::Rejected,
            Ok(events) => {
                let after = evolve_all::<A>(state.clone(), &events, now);
                counterexample.events = code(&events).to_string();
                counterexample.after = code(&after).to_string();
                counterexample.steps = steps::<A>(
                    now,
                    &counterexample.state,
                    &command,
                    &target,
                    &counterexample.context,
                    Ok(&events),
                );
                let taken = Taken { command: &command, events: &events, services: &services };
                if events.is_empty() {
                    return Ran::Kept;
                }
                match explore::quietly(|| rule.holds(&state, &after, &taken)) {
                    Ok(true) => Ran::Kept,
                    Ok(false) => Ran::Broken,
                    Err(payload) => {
                        let _ = write!(
                            counterexample.after,
                            " (the rule panics on it: {})",
                            explore::message(&*payload)
                        );
                        Ran::Broken
                    }
                }
            }
        }
    });
    Ok(match ran {
        Ok(Ran::Broken) => Confirmed::Broken(counterexample, act(command).at(now)),
        Ok(Ran::Kept) => Confirmed::Kept,
        Ok(Ran::Rejected) => Confirmed::Rejected,
        Ok(Ran::Refused) => Confirmed::Refused,
        Err(payload) => {
            let defect = explore::message(&*payload);
            counterexample.steps = steps::<A>(
                now,
                &counterexample.state,
                &command,
                &target,
                &counterexample.context,
                Err(&defect),
            );
            Confirmed::Died(Death { counterexample, defect })
        }
    })
}
