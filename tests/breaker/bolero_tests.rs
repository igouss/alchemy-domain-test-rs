use alchemy_domain_test::decision::{Decision, Slot};
use alchemy_domain_test::rewrite::{Compaction, Rewrite};
use alchemy_domain_test::telemetry::SpanName;
use alchemy_domain_test::time::ClockAt;
use alchemy_domain_test::verify::bolero::{
    all_commands, all_commands_with, check_aggregate, check_compaction, check_decision,
    check_rewrite,
};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Handles, Invariant, Message, Timestamp, rule,
};
use std::convert::Infallible;

#[test]
fn bolero_fuzz_parsers_and_timestamp() {
    bolero::check!().with_type::<String>().for_each(|s| {
        let _ = Timestamp::parse(s);
        let _ = ClockAt::parse(s);
        let _ = SpanName::parse(s);
    });
    bolero::check!().with_type::<Timestamp>().for_each(|ts| {
        let iso = ts.to_iso();
        assert_eq!(Timestamp::parse(&iso), Some(*ts));
        assert!(ts.start_of_day() <= *ts);
    });
}

#[test]
fn bolero_inductive_helpers_cover_all_commands_and_blocks() {
    #[derive(Debug, Block)]
    struct Tally;
    #[derive(Clone, Debug, Default, PartialEq, Message, bolero::TypeGenerator)]
    struct TallyState(u16);
    #[derive(Clone, Debug, PartialEq, Message, bolero::TypeGenerator)]
    enum TallyEv {
        Add(u16),
    }
    impl Aggregate for Tally {
        type State = TallyState;
        type Event = TallyEv;
        type Commands = AddTally;
        fn evolve(s: TallyState, e: &TallyEv, _: &Envelope<'_>) -> TallyState {
            let TallyEv::Add(n) = e;
            TallyState(s.0.saturating_add(*n))
        }
        fn invariants() -> Vec<Invariant<TallyState>> {
            vec![Invariant::new("AlwaysOk", rule!(|_: &TallyState| true))]
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command, bolero::TypeGenerator)]
    struct AddTally(u16);
    impl Handles<AddTally> for Tally {
        fn target(_: &AddTally) -> String {
            "t".into()
        }
        fn decide(_: &TallyState, c: &AddTally, _: &Cx<'_>) -> Result<Vec<TallyEv>, Infallible> {
            Ok(vec![TallyEv::Add(c.0)])
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command, bolero::TypeGenerator)]
    struct MoveTally(u16);
    #[derive(Debug, Block)]
    struct MoveTallyDec;
    impl Decision for MoveTallyDec {
        type Command = MoveTally;
        type Reads = (Slot<Tally>, Slot<Tally>);
        fn reads(_: &MoveTally) -> (String, String) {
            ("a".into(), "b".into())
        }
        fn decide((a, b): &mut Self::Reads, c: &MoveTally, _: &Cx<'_>) -> Result<(), Infallible> {
            a.record(TallyEv::Add(c.0));
            b.record(TallyEv::Add(c.0));
            Ok(())
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Block, bolero::TypeGenerator)]
    struct KeepTally;
    impl Rewrite for KeepTally {
        type Aggregate = Tally;
    }
    #[derive(Debug, Block)]
    struct SnapTally;
    impl Compaction for SnapTally {
        type Aggregate = Tally;
        fn rollup(s: &TallyState, _: &str, _: u64) -> Vec<TallyEv> {
            vec![TallyEv::Add(s.0)]
        }
    }

    bolero::check!().with_generator(all_commands::<Tally>()).for_each(|out| out.assert_ok());
    bolero::check!()
        .with_generator(all_commands_with::<Tally, _>(bolero::produce::<TallyState>()))
        .for_each(|out| out.assert_ok());
    bolero::check!()
        .with_type::<(TallyState, AddTally, Timestamp)>()
        .for_each(|(s, c, now)| check_aggregate::<Tally, AddTally>(s, c, *now));
    bolero::check!()
        .with_type::<((TallyState, TallyState), MoveTally, Timestamp)>()
        .for_each(|(states, c, now)| check_decision::<MoveTallyDec>(states, c, &(), *now));
    bolero::check!()
        .with_type::<(Vec<TallyEv>, Timestamp)>()
        .for_each(|(hist, now)| check_rewrite(&KeepTally, "t", hist, *now));
    bolero::check!()
        .with_type::<(TallyState, u64, Timestamp)>()
        .for_each(|(s, v, now)| check_compaction::<SnapTally>(s, "t", *v, *now));
}

// ----------------------------------------------------------------------------
