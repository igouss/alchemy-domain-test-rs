//! A counterexample confirmed: the model's values run concretely through
//! the same code, and the story that reproduces it.

use crate::explore::{self, Finished};
use alchemy_domain_test::aggregate::{Aggregate, Command, Handles};
use alchemy_domain_test::model::Services;
use alchemy_domain_test::symbolic::Symbolic;
use alchemy_domain_test::verify::prover::{ContextValue, Counterexample, Death};
use alchemy_domain_test::verify::{Action, act};
use std::fmt::{self, Write as _};

use super::command::{clock, decide_cx, evolve_all, sent};
use super::{Plan, Rule, checked};

/// How a concrete run ended, before `confirm` takes it apart.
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
/// reaches the state. Values are their `Debug` forms, which a story may need
/// written as Rust (`.into()` on a string, say). The clock goes first, so the
/// history runs at that time too: a story's clock only moves forward. `then`
/// is the events it records, or `None` where it dies.
fn steps<A: Aggregate>(
    now: &str,
    state: &str,
    command: &dyn fmt::Debug,
    target: &str,
    context: &[ContextValue],
    then: Option<&[A::Event]>,
) -> Vec<String> {
    let mut steps = vec![
        format!(".clock(Timestamp::parse({now:?}).unwrap())"),
        format!("// from {state}, a state the rules allow"),
    ];
    steps.extend(
        context
            .iter()
            .filter_map(|context| context.value.as_ref())
            .map(|value| format!(".provide({value})")),
    );
    steps.push(format!(".when({command:?})"));
    if let Some(events) = then {
        let events: Vec<String> = events.iter().map(|event| format!("{event:?}")).collect();
        steps.push(format!(
            ".then(&{}::at({target:?}), [{}])",
            A::NAME,
            events.join(", ")
        ));
    }
    steps
}

/// Build the path's inputs from its model, and run the real code on them,
/// concretely: no symbol is involved.
pub(super) fn confirm<A, C>(
    plan: &Plan<'_, A>,
    rule: Rule<'_, A::State>,
    finished: &Finished,
) -> Result<Confirmed, String>
where
    A: Handles<C>,
    A::State: Symbolic,
    C: Command + Symbolic,
{
    let model = finished.model()?;
    let (now, state, command, sent, target, (services, context)) = explore::quietly(|| {
        finished.build(model, || {
            let now = clock();
            let state = A::State::fresh("state");
            let command = C::fresh("command");
            let sent = sent();
            let target = A::target(&command);
            let mut services = Services::default();
            let mut shown = Vec::new();
            for context in plan.contexts {
                let (more, value) = (context.shown)(&format!("cx.{}", context.of.name), services);
                services = more;
                shown.push(value);
            }
            (now, state, command, sent, target, (services, shown))
        })
    })
    .map_err(|payload| {
        format!(
            "the inputs could not be built from the model: {}",
            explore::message(&*payload)
        )
    })?;
    let mut counterexample = Counterexample {
        state: format!("{state:?}"),
        command: format!("{command:?}"),
        context,
        now: now.to_iso(),
        command_id: format!("{:?}", sent.0),
        version: sent.1.to_string(),
        events: String::new(),
        after: String::new(),
        steps: Vec::new(),
    };
    let ran = explore::quietly(|| {
        if !plan
            .invariants
            .iter()
            .all(|invariant| checked(|| (invariant.holds)(&state)))
        {
            return Ran::Refused;
        }
        match A::decide(&state, &command, &decide_cx(now, sent.clone(), &services)) {
            Err(_) => Ran::Rejected,
            Ok(events) => {
                let after = evolve_all::<A>(state.clone(), &events, now);
                counterexample.events = format!("{events:?}");
                counterexample.after = format!("{after:?}");
                counterexample.steps = steps::<A>(
                    &counterexample.now,
                    &counterexample.state,
                    &command,
                    &target,
                    &counterexample.context,
                    Some(&events),
                );
                match explore::quietly(|| rule.holds(&state, &after)) {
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
            let mut steps = steps::<A>(
                &counterexample.now,
                &counterexample.state,
                &command,
                &target,
                &counterexample.context,
                None,
            );
            if let Some(last) = steps.last_mut() {
                let _ = write!(last, "  // dies: {defect}");
            }
            counterexample.steps = steps;
            Confirmed::Died(Death {
                counterexample,
                defect,
            })
        }
    })
}
