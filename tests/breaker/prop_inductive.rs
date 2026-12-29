//! Coverage-climb tests exercising `verify::proptest::inductive` pass and failure paths.

use alchemy_domain_test::decision::{Decision, Slot};
use alchemy_domain_test::rewrite::{Compaction, Rewrite};
use alchemy_domain_test::verify::proptest::{
    check_all_commands, default_config, run_all_commands, run_compaction, run_decision, run_rewrite,
};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Handles, Invariant, Message, rule,
};
use proptest::prelude::*;
use std::convert::Infallible;

#[derive(Debug, Block)]
struct Counter;

#[derive(Clone, Debug, Default, PartialEq, Message)]
struct CState(i64);

#[derive(Clone, Debug, PartialEq, Message)]
enum CEvent {
    Add(i64),
    Reset,
}

impl Aggregate for Counter {
    type State = CState;
    type Event = CEvent;
    type Commands = (Inc, Zero);
    fn evolve(s: CState, e: &CEvent, _: &Envelope<'_>) -> CState {
        match e {
            CEvent::Add(n) => CState(s.0.saturating_add(*n)),
            CEvent::Reset => CState(0),
        }
    }
    fn invariants() -> Vec<Invariant<CState>> {
        vec![Invariant::new("NonNeg", rule!(|s: &CState| s.0 >= 0))]
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Inc(i64);

impl Arbitrary for Inc {
    type Parameters = ();
    type Strategy = BoxedStrategy<Self>;
    fn arbitrary_with((): ()) -> Self::Strategy {
        (0i64..=100).prop_map(Inc).boxed()
    }
}

impl Handles<Inc> for Counter {
    fn target(_: &Inc) -> String {
        "c".into()
    }
    fn decide(_: &CState, c: &Inc, _: &Cx<'_>) -> Result<Vec<CEvent>, Infallible> {
        if c.0 < 0 {
            return Ok(vec![]);
        }
        Ok(vec![CEvent::Add(c.0)])
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Zero;

impl Arbitrary for Zero {
    type Parameters = ();
    type Strategy = Just<Self>;
    fn arbitrary_with((): ()) -> Self::Strategy {
        Just(Zero)
    }
}

impl Handles<Zero> for Counter {
    fn target(_: &Zero) -> String {
        "c".into()
    }
    fn decide(_: &CState, _: &Zero, _: &Cx<'_>) -> Result<Vec<CEvent>, Infallible> {
        Ok(vec![CEvent::Reset])
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct BadSub(i64);

#[derive(Debug, Block)]
struct BadDec;

impl Decision for BadDec {
    type Command = BadSub;
    type Reads = (Slot<Counter>, Slot<Counter>);
    fn reads(_: &BadSub) -> (String, String) {
        ("a".into(), "b".into())
    }
    fn decide((a, _): &mut Self::Reads, c: &BadSub, _: &Cx<'_>) -> Result<(), Infallible> {
        a.record(CEvent::Add(-c.0));
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Message, Block)]
struct KeepAll;

impl Rewrite for KeepAll {
    type Aggregate = Counter;
}

#[derive(Debug, Block)]
struct SnapCounter;

impl Compaction for SnapCounter {
    type Aggregate = Counter;
    fn rollup(s: &CState, _: &str, _: u64) -> Vec<CEvent> {
        vec![CEvent::Add(s.0)]
    }
}

#[derive(Debug, Block)]
struct BadSnap;

impl Compaction for BadSnap {
    type Aggregate = Counter;
    fn rollup(_: &CState, _: &str, _: u64) -> Vec<CEvent> {
        vec![]
    }
}

#[test]
fn proptest_inductive_all_helpers_pass_and_catch_violations() {
    let states = (0i64..=100).prop_map(CState);
    let cfg = default_config();

    check_all_commands::<Counter, _>(states.clone());
    assert!(run_all_commands::<Counter, _>(states.clone(), &cfg).is_ok());

    let bad_dec_strat = ((states.clone(), states.clone()), (1i64..=50).prop_map(BadSub), Just(()));
    assert!(run_decision::<BadDec, _>(bad_dec_strat, &cfg).is_err());

    let rewrite_strat =
        (Just(KeepAll), prop::collection::vec((0i64..=10).prop_map(CEvent::Add), 0..4));
    assert!(run_rewrite::<KeepAll, _>(rewrite_strat, &cfg).is_ok());

    assert!(run_compaction::<SnapCounter, _>(states.clone(), &cfg).is_ok());
    assert!(run_compaction::<BadSnap, _>((1i64..=10).prop_map(CState), &cfg).is_err());
}
