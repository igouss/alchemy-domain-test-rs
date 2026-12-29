//! Rug #7: Algorithmic complexity / cascade fuel ceiling and `Expected::any_order` backtracking.

use alchemy_domain_test::host::Host;
use alchemy_domain_test::story::{any_order, in_order};
use alchemy_domain_test::view::Emitted;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Fold, Folds, Handles, InMemory, Message, Model, Story,
    View,
};
use std::convert::Infallible;
use std::time::Instant;

#[derive(Debug, Block)]
struct FanSeed;
#[derive(Clone, Debug, PartialEq, Message)]
enum FanEv {
    Pulse(u8),
}
impl Aggregate for FanSeed {
    type State = ();
    type Event = FanEv;
    type Commands = EmitPulse;
    fn evolve((): (), _: &FanEv, _: &Envelope<'_>) {}
}
#[derive(Clone, Debug, PartialEq, Message, Command)]
struct EmitPulse;
impl Handles<EmitPulse> for FanSeed {
    fn target(_: &EmitPulse) -> String {
        "s".into()
    }
    fn decide((): &(), _: &EmitPulse, _: &Cx<'_>) -> Result<Vec<FanEv>, Infallible> {
        Ok(vec![FanEv::Pulse(0)])
    }
}

macro_rules! fan_layer {
    ($name:ident, $src:ty, $level:expr) => {
        #[derive(Debug, View)]
        #[view(sources($src), event = FanEv)]
        struct $name;
        impl Folds<$src> for $name {
            fn fold((): (), _: &Fold<'_, $src>) {}
            fn emit(_: &Fold<'_, $src>, (): &(), (): &()) -> Vec<FanEv> {
                vec![FanEv::Pulse($level); 16]
            }
        }
    };
}

fan_layer!(L1, FanSeed, 1);
fan_layer!(L2, Emitted<L1>, 2);
fan_layer!(L3, Emitted<L2>, 3);
fan_layer!(L4, Emitted<L3>, 4);
fan_layer!(L5, Emitted<L4>, 5);
fan_layer!(L6, Emitted<L5>, 6);
fan_layer!(L7, Emitted<L6>, 7);
fan_layer!(L8, Emitted<L7>, 8);

#[test]
fn exponential_view_emission_cascade_hits_fuel_ceiling() {
    let model = Model::builder("CascadeCapM")
        .aggregate(FanSeed)
        .view(L1)
        .view(L2)
        .view(L3)
        .view(L4)
        .view(L5)
        .view(L6)
        .view(L7)
        .view(L8)
        .build()
        .unwrap();
    let host = Host::builder(model).build().unwrap();
    host.send(EmitPulse).unwrap();
    let failures = host.failures();
    assert_eq!(failures.len(), 1);
    assert!(
        failures[0].to_string().contains("view emission cascade exceeded"),
        "unexpected cascade failure: {}",
        failures[0]
    );
}

#[derive(Debug, Block)]
struct SeqBox;
#[derive(Clone, Debug, PartialEq, Message)]
enum Tok {
    A,
    B,
    C,
}
impl Aggregate for SeqBox {
    type State = ();
    type Event = Tok;
    type Commands = PushToks;
    fn evolve((): (), _: &Tok, _: &Envelope<'_>) {}
}
#[derive(Clone, Debug, PartialEq, Message, Command)]
struct PushToks(Vec<Tok>);
impl Handles<PushToks> for SeqBox {
    fn target(_: &PushToks) -> String {
        "1".into()
    }
    fn decide((): &(), c: &PushToks, _: &Cx<'_>) -> Result<Vec<Tok>, Infallible> {
        Ok(c.0.clone())
    }
}

#[test]
fn expected_any_order_symmetry_breaking_rejects_duplicate_storm_fast() {
    let mut actual = vec![Tok::A; 28];
    actual.push(Tok::B);
    actual.push(Tok::C);

    let mut expected_items = vec![any_order([Tok::A]); 28];
    expected_items.push(in_order([Tok::A, Tok::B]));
    // Impossible trailing C requirement forces exhaustive search across all 28 A leaves
    // unless symmetry breaking prunes equivalent leaves.
    expected_items.truncate(28);
    expected_items.push(in_order([Tok::B, Tok::A]));
    expected_items.push(any_order([Tok::C]));

    let model = Model::builder("DosMatchM").aggregate(SeqBox).build().unwrap();
    let start = Instant::now();
    let outcome = Story::new()
        .when(PushToks(actual))
        .then(SeqBox::at("1"), (any_order(expected_items),))
        .outcome_on(&InMemory::new(model));
    assert!(outcome.is_err());
    assert!(
        start.elapsed().as_millis() < 500,
        "any_order symmetry breaking took too long: {:?}",
        start.elapsed()
    );
}
