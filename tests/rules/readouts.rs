//! The clock read out as text (`to_iso()`, `{:?}`, `{}`) reads a known time
//! only: a proof reports it as not followed.

use super::Tally;
use alchemy_domain_test::prove::Prove;
use alchemy_domain_test::prove::Verdict;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Handles, Int, Invariant, Message, Symbolic, rule,
};
use std::convert::Infallible;

#[derive(Block)]
pub(crate) struct Printed;

impl Aggregate for Printed {
    type State = Tally;
    type Event = Int;
    type Commands = (Iso, Shown);
    fn evolve(_: Tally, seen: &Int, _: &Envelope<'_>) -> Tally {
        Tally { seen: *seen }
    }
    fn invariants() -> Vec<Invariant<Tally>> {
        vec![Invariant::new("NonNegative", rule!(|t| t.seen >= 0))]
    }
}

/// Records whether the clock's ISO text is empty.
#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
pub(crate) struct Iso;

impl Handles<Iso> for Printed {
    fn target(_: &Iso) -> String {
        "one".to_string()
    }
    fn decide(_: &Tally, _: &Iso, cx: &Cx<'_>) -> Result<Vec<Int>, Infallible> {
        Ok(vec![Int::new(i64::from(cx.now().to_iso().is_empty()))])
    }
    fn reply(_: &Tally, _: &Iso) {}
}

/// Records whether the clock prints as nothing.
#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
pub(crate) struct Shown;

impl Handles<Shown> for Printed {
    fn target(_: &Shown) -> String {
        "one".to_string()
    }
    fn decide(_: &Tally, _: &Shown, cx: &Cx<'_>) -> Result<Vec<Int>, Infallible> {
        Ok(vec![Int::new(i64::from(format!("{}", cx.now()).is_empty()))])
    }
    fn reply(_: &Tally, _: &Shown) {}
}

#[test]
fn the_clock_read_out_as_text_is_not_followed() {
    let proof = Prove::new(Printed).run();
    let reason = |command| match proof.verdict("NonNegative", command) {
        Some(Verdict::NotTranslated { reason, .. }) => reason.clone(),
        other => panic!("{command}: {other:?}\n{proof}"),
    };
    assert_eq!(reason("Iso"), "a symbolic Timestamp read as milliseconds");
    assert_eq!(reason("Shown"), "a symbolic Timestamp formatted ({:?} or {})");
}
