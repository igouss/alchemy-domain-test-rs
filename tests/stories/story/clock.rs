//! The story's clock: set to a time or moved by a duration, only forward,
//! and what falls due by then fires.

use super::*;
use alchemy_domain_test::time::Timestamp;

/// Upstream: Story.test.ts "a scheduled command fires when the clock reaches it"
#[test]
#[story]
fn a_scheduled_command_fires_when_the_clock_reaches_it() {
    let c1 = Counter::at("c-1");
    let an_hour_later = Timestamp::parse("2026-01-01T01:00:00Z").expect("a time");
    Story::new()
        .clock("2026-01-01T00:00:00Z")
        .when(Cap { id: "c-1" })
        .then(&c1, [CounterEvent::Capped])
        .clock("2026-01-01T00:59:00Z")
        .then_nothing(&c1)
        .clock(an_hour_later)
        .then(&c1, [CounterEvent::Reminded])
        .check_on(&counters());
}

/// Upstream: Story.test.ts "the clock never moves back"
#[test]
#[story]
fn the_clock_never_moves_back() {
    let failed = Story::new()
        .clock("2026-01-02T00:00:00Z")
        .when(Increment { id: "c-1", by: 1 })
        .then(&Counter::at("c-1"), [CounterEvent::Incremented { by: 1, total: 1 }])
        .clock("2026-01-01T12:00:00Z")
        .outcome_on(&counters())
        .expect_err("it is already the 2nd");
    assert_eq!(failed.step(), 4);
    assert_eq!(
        failed.reason(),
        "Clock: the clock cannot move back, from 2026-01-02T00:00:00.000Z to 2026-01-01T12:00:00.000Z"
    );
    assert!(
        failed.to_string().contains(
            &[
                "  ✗ 4 Clock      expected 2026-01-02T00:00:00.000Z or later",
                "                 got      2026-01-01T12:00:00.000Z",
            ]
            .join("\n")
        ),
        "{failed}"
    );
}

/// Upstream: Story.test.ts "a command at the start time keeps the clock from moving before it"
#[test]
#[story]
fn a_command_at_the_start_time_keeps_the_clock_from_moving_before_it() {
    let failed = Story::new()
        .when(Increment { id: "c-1", by: 1 })
        .then(&Counter::at("c-1"), [CounterEvent::Incremented { by: 1, total: 1 }])
        .clock("2025-12-31T00:00:00Z")
        .outcome_on(&counters())
        .expect_err("the command ran at the start time");
    assert_eq!(
        failed.reason(),
        "Clock: the clock cannot move back, from 2026-01-01T00:00:00.000Z to 2025-12-31T00:00:00.000Z"
    );
}

/// Upstream: Story.test.ts "the first clock step may set any time, and the same time again"
#[test]
#[story]
fn the_first_clock_step_may_set_any_time_and_the_same_time_again() {
    Story::new()
        .provide(Operator("sam"))
        .clock("2025-06-01T00:00:00Z")
        .when(Increment { id: "c-1", by: 1 })
        .then(&Counter::at("c-1"), [CounterEvent::Incremented { by: 1, total: 1 }])
        .clock("2025-06-01T00:00:00Z")
        .check_on(&counters());
}

/// Upstream: Story.test.ts "advance moves the clock forward by a duration"
#[test]
#[story]
fn advance_moves_the_clock_forward_by_a_duration() {
    let c1 = Counter::at("c-1");
    Story::new()
        .when(Cap { id: "c-1" })
        .then(&c1, [CounterEvent::Capped])
        .advance(Duration::from_mins(59))
        .then_nothing(&c1)
        .advance(Duration::from_mins(1))
        .then(&c1, [CounterEvent::Reminded])
        .clock("2026-01-01T01:00:00Z")
        .check_on(&counters());
}

/// Upstream: Story.test.ts "a clock step that is not a time fails"
#[test]
#[story]
fn a_clock_step_that_is_not_a_time_fails() {
    let story = Story::new().clock("tomorrow");
    let failed = story.outcome_on(&counters()).expect_err("tomorrow is no time");
    assert_eq!(failed.step(), 1);
    assert_eq!(failed.reason(), "Clock: tomorrow is not a time");
    assert!(failed.to_string().contains("  ✗ 1 Clock      tomorrow"), "{failed}");
    assert_eq!(story.to_string(), "Story::new()\n    .clock(\"tomorrow\")");
}
