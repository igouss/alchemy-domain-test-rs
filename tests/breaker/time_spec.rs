use alchemy_domain_test::effects::Due;
use alchemy_domain_test::host::{Host, HostError, block_on};
use alchemy_domain_test::telemetry::SpanName;
use alchemy_domain_test::time::ClockAt;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Handles, InMemory, Message, Model, Policy,
    Reacts, Story, Timestamp, Trigger,
};
use std::convert::Infallible;
use std::str::FromStr;
use std::time::Duration;

// ============================================================================
// 1. Time, Timestamp, ClockAt, Clock Monotonicity & Schedule Bounds
// ============================================================================

#[test]
fn time_start_of_day_negative_and_extremes() {
    let cases = [
        Timestamp::from_millis(-1),
        Timestamp::from_millis(-86_400_000),
        Timestamp::from_millis(-86_400_001),
        Timestamp::from_millis(0),
        Timestamp::from_millis(86_399_999),
        Timestamp::from_millis(86_400_000),
        Timestamp::MIN,
        Timestamp::MAX,
        // i64::MIN moved to tests/breaker_failures.rs::bug_timestamp_start_of_day_i64_min_overflows
        Timestamp::from_millis(i64::MAX),
    ];
    for ts in cases {
        let sod = ts.start_of_day();
        assert!(
            sod <= ts,
            "start_of_day({ts:?}) = {sod:?} must be <= {ts:?} (iso={})",
            ts.to_iso()
        );
        let diff = ts.duration_since(sod);
        assert!(
            diff < Duration::from_hours(24),
            "start_of_day({ts:?}) diff {diff:?} must be < 24h"
        );
        let ts_iso = ts.to_iso();
        let sod_iso = sod.to_iso();
        // UTC date prefix before 'T' must match when ISO format contains 'T'
        if let (Some((d1, _)), Some((d2, t2))) = (ts_iso.split_once('T'), sod_iso.split_once('T')) {
            assert_eq!(d1, d2, "UTC date mismatch for {ts:?}: {ts_iso} vs {sod_iso}");
            assert_eq!(t2, "00:00:00.000Z", "start_of_day time not midnight: {sod_iso}");
        }
    }
}

#[test]
fn time_duration_since_extremes_and_ordering() {
    // Same timestamp -> zero
    assert_eq!(
        Timestamp::from_millis(42).duration_since(Timestamp::from_millis(42)),
        Duration::ZERO
    );
    // Earlier minus later -> zero
    assert_eq!(
        Timestamp::from_millis(10).duration_since(Timestamp::from_millis(20)),
        Duration::ZERO
    );
    // Within i64::MAX ms span: MIN + (MAX - MIN) == MAX
    // (full i64::MAX - i64::MIN bug moved to breaker_failures.rs)
    let t_max = Timestamp::MAX;
    let t_min = Timestamp::MIN;
    let span = t_max.duration_since(t_min);
    assert_eq!(t_min.checked_add(span), Some(t_max), "MIN + (MAX - MIN) must equal MAX");
}

#[test]
fn time_iso_parse_roundtrip_including_boundaries() {
    // Only [Timestamp::MIN, Timestamp::MAX] are documented to roundtrip parse() <-> to_iso()
    let samples = [
        Timestamp::from_millis(0),
        Timestamp::from_millis(1),
        Timestamp::from_millis(-1),
        Timestamp::from_millis(-62_167_219_200_000), // year 0000
        Timestamp::from_millis(946_684_800_000),     // 2000-01-01
        Timestamp::from_millis(951_782_400_000),     // 2000-02-29
        Timestamp::from_millis(253_402_300_799_999), // 9999-12-31T23:59:59.999Z
        Timestamp::MIN,
        Timestamp::MAX,
    ];
    for ts in samples {
        let iso = ts.to_iso();
        let parsed = Timestamp::parse(&iso);
        assert_eq!(
            parsed,
            Some(ts),
            "roundtrip failed for {ts:?}: to_iso()={iso:?}, parse={parsed:?}"
        );
        let parsed_str = Timestamp::from_str(&iso);
        assert_eq!(parsed_str.ok(), Some(ts), "FromStr failed for {iso:?}");
    }
}

#[test]
fn time_checked_add_sub_overflow() {
    assert_eq!(Timestamp::from_millis(0).checked_add(Duration::MAX), None);
    assert_eq!(Timestamp::from_millis(0).checked_sub(Duration::MAX), None);
    assert_eq!(Timestamp::from_millis(i64::MAX).checked_add(Duration::from_millis(1)), None);
    assert_eq!(Timestamp::from_millis(i64::MIN).checked_sub(Duration::from_millis(1)), None);
}

#[test]
fn time_parse_hostile_dates_and_utf8_no_panic() {
    let invalid = [
        "",
        " ",
        "not-a-time",
        "2026-00-01T00:00:00Z",
        "2026-13-01T00:00:00Z",
        "2026-01-00T00:00:00Z",
        "2026-01-32T00:00:00Z",
        "2026-01-01T24:00:00Z",
        "2026-01-01T00:60:00Z",
        "2026-01-01T00:00:61Z",
        "2026-01-01T00:00:00.Z",
        "2026-01-01T00:00:00.+00:00",
        "+2026-01-01T00:00:00Z",
        "🎉",
        "🎉🎉🎉🎉🎉🎉🎉🎉",
    ];
    for s in invalid {
        assert_eq!(Timestamp::parse(s), None, "should reject invalid timestamp {s:?}");
        assert!(matches!(ClockAt::parse(s), ClockAt::Invalid(_)), "ClockAt should reject {s:?}");
        let _ = SpanName::parse(s);
    }

    // Valid leap day
    assert!(Timestamp::parse("2000-02-29T00:00:00Z").is_some());

    // Multi-byte UTF-8 emoji placed at every byte/char offset in a valid ISO string
    let base = "2026-01-02T09:00:00.123Z";
    for i in 0..=base.len() {
        let mut s = base.to_string();
        s.insert(i, '🎉');
        let _ = Timestamp::parse(&s);
        let _ = ClockAt::parse(&s);
        let _ = SpanName::parse(&s);
    }
}

#[test]
fn clock_monotonicity_and_zero_delta() {
    #[derive(Debug, Block)]
    struct Dummy;
    #[derive(Clone, Debug, PartialEq, Message)]
    enum DummyEvent {
        Ping,
    }
    impl Aggregate for Dummy {
        type State = ();
        type Event = DummyEvent;
        type Commands = Ping;
        fn evolve((): (), _: &DummyEvent, _: &Envelope<'_>) {}
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct Ping;
    impl Handles<Ping> for Dummy {
        fn target(_: &Ping) -> String {
            "1".into()
        }
        fn decide((): &(), _: &Ping, _: &Cx<'_>) -> Result<Vec<DummyEvent>, Infallible> {
            Ok(vec![DummyEvent::Ping])
        }
    }

    let model = Model::builder("ClockM").aggregate(Dummy).build().unwrap();
    let t1 = Timestamp::parse("2026-01-02T00:00:00Z").unwrap();
    let t0 = Timestamp::parse("2026-01-01T00:00:00Z").unwrap();

    // Story: zero-delta clock move passes; backward fails
    Story::new()
        .clock(t1)
        .clock(t1)
        .advance(Duration::ZERO)
        .check_on(&InMemory::new(Model::builder("ClockM").aggregate(Dummy).build().unwrap()));

    let err = Story::new()
        .clock(t1)
        .clock(t0)
        .outcome_on(&InMemory::new(Model::builder("ClockM").aggregate(Dummy).build().unwrap()))
        .expect_err("clock moving back must fail");
    assert!(!err.reason().is_empty());

    // Host: zero-delta passes, backward returns ClockMovedBack
    let host = Host::builder(model).start(t1).build().unwrap();
    host.set_clock(t1).expect("equal clock should succeed");
    host.advance(Duration::ZERO);
    let back = host.set_clock(t0).expect_err("backward clock must error");
    assert!(matches!(back, HostError::ClockMovedBack { at, now } if at == t0 && now == t1));
}

#[test]
fn extreme_durations_in_story_host_and_schedule() {
    #[derive(Debug, Block)]
    struct TimerAgg;
    #[derive(Clone, Debug, PartialEq, Message)]
    enum TimerEvent {
        Scheduled,
    }
    impl Aggregate for TimerAgg {
        type State = ();
        type Event = TimerEvent;
        type Commands = (TriggerSched, Tick);
        fn evolve((): (), _: &TimerEvent, _: &Envelope<'_>) {}
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct TriggerSched;
    impl Handles<TriggerSched> for TimerAgg {
        fn target(_: &TriggerSched) -> String {
            "1".into()
        }
        fn decide((): &(), _: &TriggerSched, _: &Cx<'_>) -> Result<Vec<TimerEvent>, Infallible> {
            Ok(vec![TimerEvent::Scheduled])
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct Tick;
    impl Handles<Tick> for TimerAgg {
        fn target(_: &Tick) -> String {
            "1".into()
        }
        fn decide((): &(), _: &Tick, _: &Cx<'_>) -> Result<Vec<TimerEvent>, Infallible> {
            Ok(vec![])
        }
    }
    #[derive(Debug, Policy)]
    #[policy(sources(TimerAgg))]
    struct SchedPol;
    impl Reacts<TimerAgg> for SchedPol {
        async fn react(&self, fx: Effects, _: Trigger<TimerAgg>) {
            let _ = fx.schedule(Tick, Due::after(Duration::MAX)).await;
        }
    }

    let model = Model::builder("TimerM").aggregate(TimerAgg).policy(|_| SchedPol).build().unwrap();
    let host = Host::builder(model).build().unwrap();
    host.send(TriggerSched).unwrap();
    // Should not panic when settling Duration::MAX schedule
    let _ = block_on(host.settle());
    host.advance(Duration::MAX);
    let _ = block_on(host.settle());

    // Story advance(Duration::MAX) should not panic
    let model2 = Model::builder("TimerM").aggregate(TimerAgg).policy(|_| SchedPol).build().unwrap();
    let _ = Story::new().advance(Duration::MAX).outcome_on(&InMemory::new(model2));
}
