//! Targeted tests killing non-equivalent behavioral mutants discovered across Batches 1-4.

use alchemy_domain_test::host::{Host, block_on};
use alchemy_domain_test::message::Variants;
use alchemy_domain_test::query::Page;
use alchemy_domain_test::rewrite::{Batch, Compaction, Compacts, Rewrite};
use alchemy_domain_test::story::{any_order, in_order};
use alchemy_domain_test::vault::Sealed;
use alchemy_domain_test::verify::check_rewrite_step;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Defect, Effects, Envelope, Handles, InMemory, Invariant,
    Message, Model, Policy, Reacts, Story, Timestamp, Trigger, Verify, act, rule, variants,
};
use std::cell::Cell;
use std::convert::Infallible;
use std::rc::Rc;
use std::time::Duration;

#[test]
fn timestamp_parse_and_assign_boundaries() {
    #[derive(Debug, Block)]
    struct AdvAgg;
    #[derive(Clone, Debug, PartialEq, Message)]
    enum AdvEv {
        Expected,
    }
    impl Aggregate for AdvAgg {
        type State = ();
        type Event = AdvEv;
        type Commands = PingForAdvance;
        fn evolve((): (), _: &AdvEv, _: &Envelope<'_>) {}
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct PingForAdvance;
    impl Handles<PingForAdvance> for AdvAgg {
        fn target(_: &PingForAdvance) -> String {
            "1".into()
        }
        fn decide((): &(), _: &PingForAdvance, _: &Cx<'_>) -> Result<Vec<AdvEv>, Infallible> {
            Ok(vec![])
        }
    }
    assert_eq!(Timestamp::parse("2026/01-02"), None);
    assert_eq!(Timestamp::parse("2026-01/02"), None);
    assert_eq!(
        Timestamp::parse("2026-01-01T00:00:00.5Z").map(Timestamp::to_iso),
        Some("2026-01-01T00:00:00.500Z".into())
    );
    assert_eq!(
        Timestamp::parse("2026-01-01T00:00:00.05Z").map(Timestamp::to_iso),
        Some("2026-01-01T00:00:00.050Z".into())
    );
    assert_eq!(Timestamp::parse("2026-01-01T00:00:00.Z"), None);
    assert_eq!(Timestamp::parse("2026-01-01T00:00:00Zextra"), None);
    assert_eq!(Timestamp::parse("2026-01-01T00:00:00+02:00extra"), None);
    assert_eq!(Timestamp::parse("2026-01-01T00:00:00+02x00"), None);
    assert_eq!(
        Timestamp::parse("2026-01-01T10:00:00+05:30").map(Timestamp::to_iso),
        Some("2026-01-01T04:30:00.000Z".into())
    );
    assert_eq!(
        Timestamp::parse("2026-01-01T10:00:00-05:45").map(Timestamp::to_iso),
        Some("2026-01-01T15:45:00.000Z".into())
    );
    for iso in ["2000-12-31T23:59:59.999Z", "2100-12-31T00:00:00.000Z"] {
        assert_eq!(Timestamp::parse(iso).map(Timestamp::to_iso), Some(iso.into()));
    }

    let mut t = Timestamp::parse("2026-01-01T00:00:10.000Z").unwrap();
    assert_eq!(
        t.checked_sub(Duration::from_secs(4)),
        Some(Timestamp::parse("2026-01-01T00:00:06.000Z").unwrap())
    );
    t += Duration::from_secs(5);
    assert_eq!(t.to_iso(), "2026-01-01T00:00:15.000Z");
    t -= Duration::from_secs(3);
    assert_eq!(t.to_iso(), "2026-01-01T00:00:12.000Z");
    assert_eq!(Message::tag(&Timestamp::MIN), "Timestamp");
    assert_eq!(Message::tag(&Sealed::<i64>::plain("s", 1i64)), "Sealed");

    let err = Story::new()
        .advance(Duration::from_millis(90_061_005))
        .when(PingForAdvance)
        .then(AdvAgg::at("1"), [AdvEv::Expected])
        .outcome_on(&InMemory::new(Model::builder("AdvM").aggregate(AdvAgg).build().unwrap()))
        .unwrap_err()
        .to_string();
    assert!(err.contains("1d 1h 1m 1s 5ms"), "unexpected advance text: {err}");
}

#[test]
fn compaction_auto_interval_double_compact_and_rollup_seq() {
    check_auto_interval_double_compact();
    check_rollup_seq();
}

fn check_auto_interval_double_compact() {
    #[derive(Debug, Block)]
    struct Log;
    #[derive(Clone, Debug, Default, PartialEq, Message)]
    struct LogState {
        sum: i64,
        last_seq: u64,
    }
    #[derive(Clone, Debug, PartialEq, Message)]
    enum LogEvent {
        Add(i64),
        Snap { sum: i64, seq: u64 },
    }
    impl Aggregate for Log {
        type State = LogState;
        type Event = LogEvent;
        type Commands = Push;
        fn evolve(_: LogState, e: &LogEvent, env: &Envelope<'_>) -> LogState {
            match e {
                LogEvent::Add(n) => LogState { sum: *n, last_seq: env.seq },
                LogEvent::Snap { sum, seq } => LogState { sum: *sum, last_seq: *seq },
            }
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct Push(i64);
    impl Handles<Push> for Log {
        fn target(_: &Push) -> String {
            "1".into()
        }
        fn decide(_: &LogState, c: &Push, _: &Cx<'_>) -> Result<Vec<LogEvent>, Infallible> {
            Ok(vec![LogEvent::Add(c.0)])
        }
    }
    #[derive(Debug, Block)]
    struct AutoSnap;
    struct AutoImpl {
        archived: Rc<Cell<usize>>,
        seen_version: Rc<Cell<u64>>,
    }
    impl Compaction for AutoSnap {
        type Aggregate = Log;
        fn rollup(state: &LogState, _: &str, version: u64) -> Vec<LogEvent> {
            vec![LogEvent::Snap { sum: state.sum, seq: state.last_seq.max(version) }]
        }
    }
    impl Compacts<AutoSnap> for AutoImpl {
        fn after_events(&self) -> Option<u64> {
            Some(2)
        }
        fn archive(&self, batch: &Batch<'_, Log>) -> Result<(), Defect> {
            self.archived.set(self.archived.get() + 1);
            self.seen_version.set(batch.events.len() as u64);
            Ok(())
        }
    }

    let archived = Rc::new(Cell::new(0));
    let seen_version = Rc::new(Cell::new(0));
    let a = archived.clone();
    let v = seen_version.clone();
    let model = Model::builder("AutoLog")
        .aggregate(Log)
        .compaction(AutoSnap, move |_| AutoImpl { archived: a.clone(), seen_version: v.clone() })
        .build()
        .unwrap();
    let host = Host::builder(model).build().unwrap();

    host.send(Push(1)).unwrap();
    host.send(Push(2)).unwrap();
    assert_eq!(archived.get(), 0);
    host.send(Push(3)).unwrap();
    assert_eq!(archived.get(), 1);
    host.send(Push(4)).unwrap();
    host.send(Push(5)).unwrap();
    assert_eq!(archived.get(), 1, "must not re-compact until >2 events after last compaction");
    let second = host.compact(Log::at("1"), AutoSnap).unwrap();
    assert_eq!(second.compacted, 3);
    assert_eq!(archived.get(), 2);
    let noop = host.compact(Log::at("1"), AutoSnap).unwrap();
    assert_eq!(noop.compacted, 0);
    assert_eq!(archived.get(), 2);
}

fn check_rollup_seq() {
    #[derive(Debug, Block)]
    struct SeqAgg;
    #[derive(Clone, Debug, Default, PartialEq, Message)]
    struct SeqState {
        val: i64,
        seen_seq: u64,
    }
    #[derive(Clone, Debug, PartialEq, Message)]
    enum SeqEvent {
        Bump(i64),
        Snap { val: i64 },
    }
    impl Aggregate for SeqAgg {
        type State = SeqState;
        type Event = SeqEvent;
        type Commands = Bump;
        fn evolve(s: SeqState, e: &SeqEvent, env: &Envelope<'_>) -> SeqState {
            match e {
                SeqEvent::Bump(n) => SeqState { val: s.val + n, seen_seq: env.seq },
                SeqEvent::Snap { val } => {
                    if env.command_id.starts_with("compact:") && env.seq != 0 {
                        assert_eq!(env.seq, 3, "rollup event after version 2 must carry seq 3");
                    }
                    SeqState { val: *val, seen_seq: env.seq }
                }
            }
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct Bump(i64);
    impl Handles<Bump> for SeqAgg {
        fn target(_: &Bump) -> String {
            "1".into()
        }
        fn decide(_: &SeqState, c: &Bump, _: &Cx<'_>) -> Result<Vec<SeqEvent>, Infallible> {
            Ok(vec![SeqEvent::Bump(c.0)])
        }
    }
    #[derive(Debug, Block)]
    struct ManualSnap;
    impl Compaction for ManualSnap {
        type Aggregate = SeqAgg;
        fn rollup(s: &SeqState, _: &str, _: u64) -> Vec<SeqEvent> {
            vec![SeqEvent::Snap { val: s.val }]
        }
    }
    impl Compacts<ManualSnap> for ManualSnap {}

    let seq_model = Model::builder("SeqSnap")
        .aggregate(SeqAgg)
        .compaction(ManualSnap, |_| ManualSnap)
        .build()
        .unwrap();
    let seq_host = Host::builder(seq_model).build().unwrap();
    seq_host.send(Bump(1)).unwrap();
    seq_host.send(Bump(2)).unwrap();
    let _ = seq_host.compact(SeqAgg::at("1"), ManualSnap);
}

#[test]
fn rewrite_step_changes_filter_and_variants_raw_ident() {
    #[derive(Debug, Block)]
    struct Mix;
    #[derive(Clone, Debug, Default, PartialEq, Message)]
    struct MixState {
        kept: i64,
        scrubbed: i64,
    }
    #[derive(Clone, Debug, PartialEq, Message)]
    enum MixEvent {
        Keep(i64),
        Scrub(i64),
    }
    impl Aggregate for Mix {
        type State = MixState;
        type Event = MixEvent;
        type Commands = ();
        fn evolve(mut s: MixState, e: &MixEvent, _: &Envelope<'_>) -> MixState {
            match e {
                MixEvent::Keep(n) => s.kept += n,
                MixEvent::Scrub(n) => s.scrubbed += n,
            }
            s
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Block)]
    struct ScrubOnly;
    impl Rewrite for ScrubOnly {
        type Aggregate = Mix;
        const CHANGES: Variants<MixEvent> = variants![MixEvent::Scrub];
        fn event(&self, e: &MixEvent, _: &Envelope<'_>) -> Option<MixEvent> {
            match e {
                MixEvent::Scrub(_) => Some(MixEvent::Scrub(0)),
                MixEvent::Keep(_) => panic!("CHANGES filter must never pass Keep events"),
            }
        }
    }

    let out = check_rewrite_step::<ScrubOnly>(
        &ScrubOnly,
        "1",
        &[MixEvent::Keep(7), MixEvent::Scrub(99)],
        Timestamp::from_millis(0),
    )
    .unwrap();
    assert_eq!(out, MixState { kept: 7, scrubbed: 0 });

    let unknown = Variants::<MixEvent>::of(&["crate::MixEvent::r#Nope"], |_| false);
    assert!(unknown.is_none());
    let known = Variants::<MixEvent>::of(&["crate::MixEvent::r#Keep"], |_| true);
    assert!(known.is_some());
}

#[test]
fn enforce_invariants_seq_noop_and_display() {
    #[derive(Debug, Block)]
    struct SeqCheck;
    #[derive(Clone, Debug, Default, PartialEq, Message)]
    struct ScState {
        val: i64,
        last_seq: u64,
    }
    #[derive(Clone, Debug, PartialEq, Message)]
    enum ScEvent {
        Set(i64),
    }
    impl Aggregate for SeqCheck {
        type State = ScState;
        type Event = ScEvent;
        type Commands = Write;
        fn evolve(_: ScState, e: &ScEvent, env: &Envelope<'_>) -> ScState {
            let ScEvent::Set(v) = e;
            ScState { val: *v, last_seq: env.seq }
        }
        fn invariants() -> Vec<Invariant<ScState>> {
            vec![Invariant::new(
                "GoodState",
                rule!(|s| s.val >= 0 && (s.val != 3 || s.last_seq == 3)),
            )]
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct Write(Option<i64>);
    impl Handles<Write> for SeqCheck {
        fn target(_: &Write) -> String {
            "s1".into()
        }
        fn decide(_: &ScState, c: &Write, _: &Cx<'_>) -> Result<Vec<ScEvent>, Infallible> {
            Ok(c.0.into_iter().map(ScEvent::Set).collect())
        }
    }

    let model = Model::builder("SeqInv").aggregate(SeqCheck).build().unwrap();
    let host = Host::builder(model.clone()).enforce_invariants().build().unwrap();
    host.send(Write(Some(1))).unwrap();
    host.send(Write(Some(2))).unwrap();
    host.send(Write(Some(3))).unwrap();
    let err = host.send(Write(Some(-1))).unwrap_err().to_string();
    assert!(err.contains("Write"), "missing command name: {err}");
    assert!(err.contains("SeqCheck/s1"), "missing stream name: {err}");
    assert!(err.contains("GoodState"), "missing invariant name: {err}");

    let in_mem = InMemory::new(model).enforce_invariants();
    Story::new()
        .given(SeqCheck::at("s1"), [ScEvent::Set(-5)])
        .when(Write(None))
        .then(SeqCheck::at("s1"), [] as [ScEvent; 0])
        .check_on(&in_mem);
}

#[test]
fn redeliver_writes_events_and_vec_expected_and_page_fmt_code() {
    check_redeliver_writes_events();
    check_vec_expected_and_page_fmt_code();
}

fn check_redeliver_writes_events() {
    #[derive(Debug, Block)]
    struct Ping;
    #[derive(Clone, Debug, Default, PartialEq, Message)]
    struct PingState(i64);
    #[derive(Clone, Debug, PartialEq, Message)]
    enum PingEvent {
        Pinged,
        Counted,
    }
    #[derive(Debug, Block)]
    struct RejectOnce;
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    #[command(rejection = NoRej)]
    struct TryReject;
    #[derive(Clone, Debug, PartialEq, Message)]
    struct NoRej;
    impl Aggregate for Ping {
        type State = PingState;
        type Event = PingEvent;
        type Commands = (SendPing, BumpCount, TryReject);
        fn evolve(s: PingState, e: &PingEvent, _: &Envelope<'_>) -> PingState {
            match e {
                PingEvent::Pinged => s,
                PingEvent::Counted => PingState(s.0 + 1),
            }
        }
        fn invariants() -> Vec<Invariant<PingState>> {
            vec![Invariant::new("AtMostOne", rule!(|s| s.0 <= 1))]
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct SendPing;
    impl Handles<SendPing> for Ping {
        fn target(_: &SendPing) -> String {
            "1".into()
        }
        fn decide(_: &PingState, _: &SendPing, _: &Cx<'_>) -> Result<Vec<PingEvent>, Infallible> {
            Ok(vec![PingEvent::Pinged])
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct BumpCount;
    impl Handles<BumpCount> for Ping {
        fn target(_: &BumpCount) -> String {
            "1".into()
        }
        fn decide(_: &PingState, _: &BumpCount, _: &Cx<'_>) -> Result<Vec<PingEvent>, Infallible> {
            Ok(vec![PingEvent::Counted])
        }
    }
    impl Handles<TryReject> for Ping {
        fn target(_: &TryReject) -> String {
            "1".into()
        }
        fn decide(_: &PingState, _: &TryReject, _: &Cx<'_>) -> Result<Vec<PingEvent>, NoRej> {
            Err(NoRej)
        }
    }
    #[derive(Debug, Block)]
    struct BadHandler(Rc<Cell<usize>>);
    impl Policy for BadHandler {
        type Sources = (Ping,);
    }
    impl Reacts<Ping> for BadHandler {
        async fn react(&self, fx: Effects, trigger: Trigger<Ping>) {
            if matches!(trigger.event, PingEvent::Pinged) {
                let n = self.0.get() + 1;
                self.0.set(n);
                let _ = fx.send_as(format!("rej-{n}"), TryReject).await;
                let _ = fx.send_as(format!("fresh-{n}"), BumpCount).await;
            }
        }
    }
    let _ = RejectOnce;

    let n = Rc::new(Cell::new(0));
    let n2 = n.clone();
    let model = Model::builder("RedelivM")
        .aggregate(Ping)
        .policy(move |_| BadHandler(n2.clone()))
        .build()
        .unwrap();
    let err = Verify::new(&InMemory::new(model))
        .commands([act(SendPing)])
        .depth(1)
        .walks(0, 0)
        .redeliver(true)
        .run()
        .unwrap_err();
    assert!(
        err.message().contains("redelivered") || err.message().contains("again"),
        "expected redelivery note when redelivery writes events: {}",
        err.message()
    );
}

fn check_vec_expected_and_page_fmt_code() {
    #[derive(Clone, Debug, PartialEq, Message)]
    enum Ev {
        N(i64),
    }
    #[derive(Debug, Block)]
    struct VecAgg;
    impl Aggregate for VecAgg {
        type State = ();
        type Event = Ev;
        type Commands = EmitTwo;
        fn evolve((): (), _: &Ev, _: &Envelope<'_>) {}
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct EmitTwo;
    impl Handles<EmitTwo> for VecAgg {
        fn target(_: &EmitTwo) -> String {
            "1".into()
        }
        fn decide((): &(), _: &EmitTwo, _: &Cx<'_>) -> Result<Vec<Ev>, Infallible> {
            Ok(vec![Ev::N(1), Ev::N(2)])
        }
    }
    #[derive(alchemy_domain_test::query::Query)]
    #[query(rows = i64)]
    struct PagedQ;

    let items = vec![1i64, 2i64];
    let items2 = vec![1i64, 2i64];
    let vm = Model::builder("VecM").aggregate(VecAgg).build().unwrap();
    let host = Host::builder(vm).build().unwrap();
    let _ = block_on(host.settle());
    let vm2 = Model::builder("VecM").aggregate(VecAgg).build().unwrap();
    Story::new()
        .when(EmitTwo)
        .then(VecAgg::at("1"), (any_order(items.into_iter().map(Ev::N).collect::<Vec<_>>()),))
        .check_on(&InMemory::new(vm2));
    let vm3 = Model::builder("VecM").aggregate(VecAgg).build().unwrap();
    Story::new()
        .when(EmitTwo)
        .then(VecAgg::at("1"), (in_order(items2.into_iter().map(Ev::N).collect::<Vec<_>>()),))
        .check_on(&InMemory::new(vm3));

    let page = Page { entries: vec![1i64, 2i64], cursor: Some("c1".into()) };
    let printed = format!("{page:?}");
    assert!(printed.contains("cursor") && printed.contains("c1"));

    let s = Story::new()
        .query_page(PagedQ, (), alchemy_domain_test::query::PageOptions::new(), page)
        .to_string();
    assert!(s.contains("Page") && s.contains("entries") && s.contains("c1"), "unexpected: {s}");
}
