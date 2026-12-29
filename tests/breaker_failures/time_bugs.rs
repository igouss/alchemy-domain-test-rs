use alchemy_domain_test::Timestamp;
use alchemy_domain_test::time::ClockAt;
use std::time::Duration;

// 1. Time parsing accepts impossible calendar dates (src/time/timestamp.rs:88-95)
//    Contract: Timestamp::parse("...") "Parse an RFC 3339 time ... or a date"
// ----------------------------------------------------------------------------

#[test]
#[ignore = "known bug reproducer: Timestamp::parse accepts non-leap Feb 29"]
fn bug_timestamp_parse_accepts_non_leap_feb_29() {
    assert_eq!(
        Timestamp::parse("2026-02-29T00:00:00Z"),
        None,
        "2026 is not a leap year; silently rolled over to 2026-03-01"
    );
}

#[test]
#[ignore = "known bug reproducer: Timestamp::parse accepts century non-leap and April 31"]
fn bug_timestamp_parse_accepts_century_non_leap_and_april_31() {
    for bad in ["1900-02-29", "2100-02-29T00:00:00Z", "2026-04-31", "2026-02-31T00:00:00Z"] {
        assert_eq!(Timestamp::parse(bad), None, "impossible date {bad:?} must return None");
        assert!(
            matches!(ClockAt::parse(bad), ClockAt::Invalid(_)),
            "ClockAt::parse must reject impossible date {bad:?}"
        );
    }
}

// 2. Time parsing accepts invalid timezone offsets (src/time/timestamp.rs:134-141)
//    Contract: RFC 3339 offsets require hour in 00..=23 and minute in 00..=59.
// ----------------------------------------------------------------------------

#[test]
#[ignore = "known bug reproducer: Timestamp::parse accepts invalid timezone offset"]
fn bug_timestamp_parse_accepts_invalid_tz_offset() {
    for bad in [
        "2026-01-01T00:00:00+24:00",
        "2026-01-01T00:00:00-24:00",
        "2026-01-01T00:00:00+00:60",
        "2026-01-01T00:00:00-00:60",
        "2026-01-01T00:00:00+99:99",
    ] {
        assert_eq!(Timestamp::parse(bad), None, "invalid offset {bad:?} must return None");
    }
}

// ----------------------------------------------------------------------------
// 3. Timestamp::start_of_day overflows on i64::MIN (src/time/timestamp.rs:148-151)
//    Debug panics; release wraps to year +292,278,994.
// ----------------------------------------------------------------------------

#[test]
#[ignore = "known bug reproducer: Timestamp::start_of_day overflows on i64::MIN"]
fn bug_timestamp_start_of_day_i64_min_overflows() {
    let ts = Timestamp::from_millis(i64::MIN);
    let sod = ts.start_of_day();
    assert!(sod <= ts, "start_of_day({ts:?}) = {sod:?} must be <= {ts:?}");
}

// ----------------------------------------------------------------------------
// 4. Timestamp::duration_since saturates at i64::MAX millis instead of u64::MAX
//    (src/time/timestamp.rs:174-176)
//    Contract: "The duration elapsed since `earlier`, saturating at zero if `self < earlier`."
// ----------------------------------------------------------------------------

#[test]
#[ignore = "known bug reproducer: Timestamp::duration_since clamps at i64::MAX millis"]
fn bug_timestamp_duration_since_clamps_at_i64_max() {
    let max = Timestamp::from_millis(i64::MAX);
    let min = Timestamp::from_millis(i64::MIN);
    assert_eq!(
        max.duration_since(min),
        Duration::from_millis(u64::MAX),
        "elapsed span across epoch exceeds i64::MAX ms but fits in u64::MAX ms"
    );
}

// ----------------------------------------------------------------------------
