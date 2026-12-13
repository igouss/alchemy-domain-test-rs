//! The counting model `Verify`'s own tests verify: a counter, and a command that adds to it.

use crate::verify::{Standing, Unproved};
use crate::{
    Aggregate, Block, Cx, Envelope, Handles, InMemory, Invariant, Model, Verify, act, rule,
};

#[derive(Clone, Debug, Default, PartialEq, alchemy_domain_derive::Message)]
pub(super) struct Counter {
    pub(super) value: i64,
}

#[derive(Block)]
pub(super) struct Count;
impl Aggregate for Count {
    type State = Counter;
    type Event = i64;
    type Commands = Add;
    fn evolve(_: Counter, value: &i64, _: &Envelope<'_>) -> Counter {
        Counter { value: *value }
    }
    fn invariants() -> Vec<Invariant<Counter>> {
        vec![Invariant::new("NonNegative", rule!(|c| c.value >= 0))]
    }
}

#[derive(
    Clone, Debug, PartialEq, alchemy_domain_derive::Message, alchemy_domain_derive::Command,
)]
#[command(rejection = &'static str)]
pub(super) struct Add(pub(super) i64);
impl Handles<Add> for Count {
    fn target(_: &Add) -> String {
        "c".into()
    }
    fn decide(state: &Counter, add: &Add, _: &Cx<'_>) -> Result<Vec<i64>, &'static str> {
        if add.0 <= 0 {
            return Err("not positive");
        }
        Ok(vec![state.value + add.0])
    }
}

#[test]
fn without_a_prover_no_rule_is_proved() {
    let model = InMemory::new(Model::builder("Counting").aggregate(Count).build().unwrap());
    let report = Verify::new(&model)
        .commands([act(Add(1)), act(Add(-1))])
        .walks(2, 3)
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    let rule = &report.rules()[0];
    assert_eq!(rule.standing(), Standing::Checked);
    assert!(matches!(rule.unproved(), Some(Unproved::NoProof)), "{report}");
    assert_eq!(
        report.to_string(),
        "  ✓ Count.NonNegative (invariant): checked, looked at 7 times\n  8 sequences run, with each event delivered twice, each reaction also run behind the others that wait"
    );
}
