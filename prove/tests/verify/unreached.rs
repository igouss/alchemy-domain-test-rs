//! A rule broken only from states no sequence reaches is `Checked`, with the
//! counterexample.

use super::rule;
use alchemy_domain_prove::Prove;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::prover::Unproved;
use alchemy_domain_test::verify::prover::Verdict;
use alchemy_domain_test::verify::{RuleId, Standing};

#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
pub(crate) struct DialState {
    pub(crate) level: Int,
}

#[derive(Block)]
pub(crate) struct Dial;

impl Aggregate for Dial {
    type State = DialState;
    type Event = Int;
    type Commands = (Turn, Double);
    fn evolve(_: DialState, level: &Int, _: &Envelope<'_>) -> DialState {
        DialState { level: *level }
    }
    fn invariants() -> Vec<Invariant<DialState>> {
        vec![Invariant::new("InRange", |d| d.level >= 0 && d.level <= 1_000)]
    }
}

/// Turns the dial up by a little, never past 100.
#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
#[command(rejection = &'static str)]
pub(crate) struct Turn {
    pub(crate) by: Int,
}

impl Handles<Turn> for Dial {
    fn target(_: &Turn) -> String {
        "one".to_string()
    }
    fn decide(s: &DialState, c: &Turn, _: &Cx<'_>) -> Result<Vec<Int>, &'static str> {
        if c.by <= 0 || c.by > 10 || s.level + c.by > 100 {
            return Err("too far");
        }
        Ok(vec![s.level + c.by])
    }
    fn reply(_: &DialState, _: &Turn) {}
}

/// Doubles a level up to 600: past 1000 from 501, which no sequence of turns reaches.
#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
#[command(rejection = &'static str)]
pub(crate) struct Double;

impl Handles<Double> for Dial {
    fn target(_: &Double) -> String {
        "one".to_string()
    }
    fn decide(s: &DialState, _: &Double, _: &Cx<'_>) -> Result<Vec<Int>, &'static str> {
        if s.level > 600 {
            return Err("too high");
        }
        Ok(vec![s.level * 2])
    }
    fn reply(_: &DialState, _: &Double) {}
}

#[test]
#[story]
fn a_rule_broken_only_from_unreached_states_is_checked_with_the_counterexample() {
    let not = Verify::new(&InMemory::new(Model::builder("Dials").aggregate(Dial).build().unwrap()))
        .commands([act(Turn { by: 5 }), act(Double)])
        .walks(5, 6)
        .prove(Prove::new(Dial))
        .require_proved([RuleId::new("Dial", "InRange")])
        .run()
        .expect_err("InRange is only checked");
    let rule = rule(&not.report, &RuleId::new("Dial", "InRange"));
    assert_eq!(rule.standing, Standing::Checked);
    let Some(Unproved::Verdict { command: "Double", verdict: Verdict::Violated(c) }) =
        &rule.unproved
    else {
        panic!("{not}")
    };
    assert!(c.state.starts_with("DialState { level: 5"), "{c:?}");
    let message = not.message;
    assert!(
        message.contains("Dial.InRange is required to be proved, and is only checked"),
        "{message}"
    );
    assert!(
        message.contains("not proved: Double breaks it from DialState { level: 5"),
        "{message}"
    );
    assert!(message.contains("a state the rules allow"), "{message}");
    assert!(
        message.contains("If none can, say so in an invariant, and this one is proved."),
        "{message}"
    );
    assert!(message.contains(".when(Double)"), "{message}");
    assert!(message.contains(".then(&Dial::at(\"one\"), [1"), "{message}");
}
