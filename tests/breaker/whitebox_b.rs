use alchemy_domain_test::decision::{Decision, DecisionStates, Slot};
use alchemy_domain_test::host::{Host, block_on};
use alchemy_domain_test::model::Services;
use alchemy_domain_test::projection::{Batches, Projection, Projects};
use alchemy_domain_test::saga::{Executes, Saga, SagaStatus};
use alchemy_domain_test::stream::{Stream, StreamWrites};
use alchemy_domain_test::telemetry::{Decider, SpanName};
use alchemy_domain_test::vault::Sealed;
use alchemy_domain_test::verify::check_decision_step;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Defect, Effects, Envelope, Fold, Handles, Invariant, Message,
    Model, Timestamp, rule,
};
use std::cell::Cell;
use std::convert::Infallible;
use std::rc::Rc;
use std::time::Duration;

// ----------------------------------------------------------------------------
// 6. SpanName::parse edge cases
// ----------------------------------------------------------------------------

#[test]
fn span_name_parse_edge_cases() {
    assert_eq!(SpanName::parse(""), None);
    assert_eq!(SpanName::parse("Domain."), None);
    assert_eq!(SpanName::parse("Domain.unknown Foo"), None);
    assert_eq!(SpanName::parse("Domain.receipt OnlyOne"), None);
    assert_eq!(SpanName::parse("Domain.schedule OnlyOne"), None);
    assert_eq!(SpanName::parse("Domain.external OnlyOne"), None);
    assert_eq!(SpanName::parse("Domain.rewrite OnlyOne"), None);
    assert_eq!(SpanName::parse("Domain.compact OnlyOne"), None);
    assert!(matches!(
        SpanName::parse("Domain.send MyDec"),
        Some(SpanName::Send(Decider::Decision(_)))
    ));
    assert!(matches!(
        SpanName::parse("Domain.decide Agg.Cmd"),
        Some(SpanName::Decide(Decider::Aggregate { .. }))
    ));
    // Valid roundtrip of Validate
    let v = SpanName::Validate("MyView".into());
    assert_eq!(SpanName::parse(&v.to_string()), Some(v));
}

// ----------------------------------------------------------------------------
// 7. Timestamp::parse edge cases (leap second, space sep, lowercase t/z, date-only)
// ----------------------------------------------------------------------------

#[test]
fn timestamp_parse_rfc3339_variants_and_sub_ms_truncation() {
    assert_eq!(Timestamp::parse("2026-01-02"), Timestamp::parse("2026-01-02T00:00:00.000Z"));
    assert_eq!(
        Timestamp::parse("2026-01-02t09:00:00.123999z"),
        Timestamp::parse("2026-01-02T09:00:00.123Z")
    );
    assert_eq!(
        Timestamp::parse("  2026-01-02 09:00:00+02:00  "),
        Timestamp::parse("2026-01-02T07:00:00Z")
    );
    assert_eq!(Timestamp::parse("2026-01-02T09:00"), Timestamp::parse("2026-01-02T09:00:00Z"));
    // Second 60 (leap second) rolls to next minute without panicking
    assert!(Timestamp::parse("2026-01-01T00:00:60Z").is_some());
}

// ----------------------------------------------------------------------------
// 8. Decision::Vec<Slot> aliasing in check_decision_step
// ----------------------------------------------------------------------------

#[test]
fn decision_vec_slot_check_step() {
    #[derive(Debug, Block)]
    struct BoxAgg;
    #[derive(Clone, Debug, Default, PartialEq, Message)]
    struct BoxState(i64);
    #[derive(Clone, Debug, PartialEq, Message)]
    enum BoxEvent {
        Add(i64),
    }
    impl Aggregate for BoxAgg {
        type State = BoxState;
        type Event = BoxEvent;
        type Commands = ();
        fn evolve(s: BoxState, e: &BoxEvent, _: &Envelope<'_>) -> BoxState {
            let BoxEvent::Add(n) = e;
            BoxState(s.0 + n)
        }
        fn invariants() -> Vec<Invariant<BoxState>> {
            vec![Invariant::new("Cap", rule!(|s| s.0 <= 10))]
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct AddMany(Vec<String>, i64);
    #[derive(Debug, Block)]
    struct AddManyDec;
    impl Decision for AddManyDec {
        type Command = AddMany;
        type Reads = Vec<Slot<BoxAgg>>;
        fn reads(c: &AddMany) -> Vec<String> {
            c.0.clone()
        }
        fn decide(slots: &mut Self::Reads, c: &AddMany, _: &Cx<'_>) -> Result<(), Infallible> {
            for s in slots {
                s.record(BoxEvent::Add(c.1));
            }
            Ok(())
        }
    }

    let states: DecisionStates<AddManyDec> = vec![BoxState(4), BoxState(4)];
    let cmd = AddMany(vec!["same".into(), "same".into()], 4);
    // 4 + 4 + 4 = 12 > 10 -> MUST fail invariant Cap!
    let res = check_decision_step::<AddManyDec>(
        &states,
        &cmd,
        &Cx::new(Timestamp::from_millis(0), "c1", &Services::default()),
    );
    assert!(res.is_err(), "aliased Vec<Slot> adding 4+4+4=12 must violate Cap(<=10)");
}

// ----------------------------------------------------------------------------
// 9. Batched projection: flush failure vs apply_writes partial failure
// ----------------------------------------------------------------------------

#[test]
fn batched_projection_apply_writes_partial_failure_reported() {
    #[derive(Debug, Block)]
    struct Src;
    #[derive(Clone, Debug, PartialEq, Message)]
    enum SrcEvent {
        Good,
        BadUnsealed(Sealed<String>),
    }
    impl Aggregate for Src {
        type State = ();
        type Event = SrcEvent;
        type Commands = EmitGood;
        fn evolve((): (), _: &SrcEvent, _: &Envelope<'_>) {}
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct EmitGood;
    impl Handles<EmitGood> for Src {
        fn target(_: &EmitGood) -> String {
            "1".into()
        }
        fn decide((): &(), _: &EmitGood, _: &Cx<'_>) -> Result<Vec<SrcEvent>, Infallible> {
            Ok(vec![SrcEvent::Good, SrcEvent::Good])
        }
    }
    #[derive(Debug, Stream)]
    #[stream(event = SrcEvent)]
    struct Out;
    #[derive(Debug, Projection)]
    #[projection(sources(Src), writes(Out), batches)]
    struct SecondBad {
        n: usize,
        _rebuilt: Rc<Cell<usize>>,
    }
    impl Projects<Src> for SecondBad {
        fn project(&mut self, _: &Fold<'_, Src>, out: &mut StreamWrites) -> Result<(), Defect> {
            self.n += 1;
            if self.n == 1 {
                out.append(Out, SrcEvent::Good);
            } else {
                out.append(Out, SrcEvent::BadUnsealed(Sealed::plain("alice", "leak")));
            }
            Ok(())
        }
    }
    impl Batches for SecondBad {
        fn flush(&mut self) -> Result<(), Defect> {
            Ok(())
        }
    }

    let rebuilt = Rc::new(Cell::new(0));
    let r2 = rebuilt.clone();
    let model = Model::builder("PartialM")
        .aggregate(Src)
        .stream(Out)
        .projection_in_batches(2, move |_| {
            r2.set(r2.get() + 1);
            SecondBad { n: 0, _rebuilt: r2.clone() }
        })
        .build()
        .unwrap();
    let host = Host::builder(model).build().unwrap();
    host.send(EmitGood).unwrap();
    assert!(!host.failures().is_empty(), "unsealed append on 2nd input must record failure");
    assert!(rebuilt.get() >= 2, "projection must be rebuilt after failed batch");
}

// ----------------------------------------------------------------------------
// 10. Effects::sleep(Duration::MAX) wakes cleanly on advance(Duration::MAX)
// ----------------------------------------------------------------------------

#[test]
fn sleep_duration_max_wakes_on_advance_max() {
    #[derive(Debug, Saga)]
    #[saga(output = bool)]
    struct LongSleep;
    struct Exec;
    impl Executes<LongSleep> for Exec {
        async fn run(&self, fx: Effects, _: String, (): ()) -> Result<bool, Infallible> {
            fx.sleep(Duration::MAX).await;
            Ok(true)
        }
    }
    let model = Model::builder("SleepMaxM").saga(LongSleep, |_| Exec).build().unwrap();
    let host = Host::builder(model).start(Timestamp::from_millis(0)).build().unwrap();
    host.start(LongSleep, "s", ()).unwrap();
    block_on(host.settle()).unwrap();
    assert_eq!(host.next_wake(), Some(Timestamp::from_millis(i64::MAX)));
    host.advance(Duration::MAX);
    block_on(host.settle()).unwrap();
    assert_eq!(host.status(LongSleep, "s").unwrap(), SagaStatus::Completed(true));
}

// ----------------------------------------------------------------------------
