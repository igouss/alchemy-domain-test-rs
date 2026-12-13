//! A state's range is assumed of every state a proof starts from: the
//! initial state has to be one, or nothing is proved from it.

use crate::snapshot::assert_snapshot;
use alchemy_domain_test::prove::Prove;
use alchemy_domain_test::verify::Unproved;
use alchemy_domain_test::verify::{RuleId, Standing};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Handles, InMemory, Int, Invariant, Message, Model,
    Str, Symbolic, Verify, act, rule, story,
};
use std::convert::Infallible;

/// A dial set from 1 to 5, which starts at 0: out of its range.
#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
pub(crate) struct DialState {
    #[symbolic(range = 1..=5)]
    pub(crate) level: Int,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct Turned {
    pub(crate) level: Int,
}

#[derive(Block)]
pub(crate) struct Dial;

impl Aggregate for Dial {
    type State = DialState;
    type Event = Turned;
    type Commands = Turn;
    fn evolve(_: DialState, event: &Turned, _: &Envelope<'_>) -> DialState {
        DialState { level: event.level }
    }
    fn invariants() -> Vec<Invariant<DialState>> {
        vec![Invariant::new("AtMostFive", rule!(|dial| dial.level <= 5))]
    }
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
pub(crate) struct Turn {
    pub(crate) id: Str,
    #[symbolic(range = 1..=5)]
    pub(crate) level: Int,
}

impl Handles<Turn> for Dial {
    fn target(command: &Turn) -> String {
        command.id.to_string()
    }
    fn decide(_: &DialState, command: &Turn, _: &Cx<'_>) -> Result<Vec<Turned>, Infallible> {
        Ok(vec![Turned { level: command.level }])
    }
    fn reply(_: &DialState, _: &Turn) {}
}

#[test]
#[story]
fn an_initial_state_out_of_its_range_proves_nothing() {
    let proof = Prove::new(Dial).run();
    assert!(!proof.fits().initial, "{proof}");
    assert!(proof.fits().commands[0].verdict.is_proved(), "{proof}");
    assert!(
        (proof.to_string().lines()).any(|line| line == "    ✗ the initial state is not one"),
        "{proof}"
    );
    assert!(!proof.proved());
    let model = InMemory::new(Model::builder("Dials").aggregate(Dial).build().unwrap());
    let report = Verify::new(&model)
        .commands([act(Turn { id: "d-1", level: 3 })])
        .walks(0, 0)
        .prove(Prove::new(Dial))
        .run()
        .expect("no level is past five");
    let rule = &report.rules()[0];
    assert_eq!(rule.id(), Some(&RuleId::new("Dial", "AtMostFive")));
    assert_eq!(rule.standing(), Standing::Checked);
    assert!(matches!(rule.unproved(), Some(Unproved::StartsOutside)), "{report}");
    assert_snapshot!("an_initial_state_out_of_its_range_proves_nothing", report.to_string());
}

/// A gauge every reading sets to five, which starts at zero.
#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
pub(crate) struct GaugeState {
    pub(crate) level: Int,
}

#[derive(Block)]
pub(crate) struct Gauge;

impl Aggregate for Gauge {
    type State = GaugeState;
    type Event = Turned;
    type Commands = Fill;
    fn evolve(_: GaugeState, event: &Turned, _: &Envelope<'_>) -> GaugeState {
        GaugeState { level: event.level }
    }
    fn invariants() -> Vec<Invariant<GaugeState>> {
        vec![Invariant::new("NeverEmpty", rule!(|gauge| gauge.level != 0))]
    }
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
pub(crate) struct Fill {
    pub(crate) id: Str,
}

impl Handles<Fill> for Gauge {
    fn target(command: &Fill) -> String {
        command.id.to_string()
    }
    fn decide(_: &GaugeState, _: &Fill, _: &Cx<'_>) -> Result<Vec<Turned>, Infallible> {
        Ok(vec![Turned { level: Int::new(5) }])
    }
    fn reply(_: &GaugeState, _: &Fill) {}
}

#[test]
#[story]
fn an_initial_state_that_breaks_a_rule_every_command_keeps_proves_it_nothing() {
    let proof = Prove::new(Gauge).run();
    assert!(proof.verdict("NeverEmpty", "Fill").unwrap().is_proved(), "{proof}");
    assert!(
        (proof.to_string().lines()).any(|line| line == "    ✗ the initial state breaks it"),
        "{proof}"
    );
    let model = InMemory::new(Model::builder("Gauges").aggregate(Gauge).build().unwrap());
    let report = Verify::new(&model)
        .commands([act(Fill { id: "g-1" })])
        .walks(0, 0)
        .prove(Prove::new(Gauge))
        .run()
        .expect("every reading leaves the gauge at five");
    let rule = &report.rules()[0];
    assert_eq!(rule.id(), Some(&RuleId::new("Gauge", "NeverEmpty")));
    assert_eq!(rule.standing(), Standing::Checked);
    assert!(matches!(rule.unproved(), Some(Unproved::Initially)), "{report}");
    assert_snapshot!(
        "an_initial_state_that_breaks_a_rule_every_command_keeps_proves_it_nothing",
        report.to_string()
    );
}
