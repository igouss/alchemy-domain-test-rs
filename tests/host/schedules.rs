//! Scheduling on a host: upstream's Schedule.test.ts, its live tests (on
//! the `InMemory` platform's client) and its lagging-clock one, with a
//! deposit of 1 scheduled where upstream schedules a hold's expiry.

use alchemy_domain_test::host::{
    Due, ScheduleReceipt, SendOptions, UnscheduleError, UnscheduleErrorKind,
};
use alchemy_domain_test::prelude::*;
use std::time::Duration;

use super::customers::Account;
use super::{Bank, deposit};

fn balance(bank: &Bank, id: &str) -> i64 {
    bank.host.state(&Account::at(id)).balance
}

/// An unschedule of a deposit to `id` under `command_id` that failed so.
fn refused(kind: UnscheduleErrorKind, id: &str, command_id: &str) -> UnscheduleError {
    UnscheduleError {
        kind,
        stream: Account::at(id).stream(),
        command_id: command_id.into(),
    }
}

/// Let the clock run on by `by`, and what falls due fire.
fn wait(bank: &Bank, by: Duration) {
    bank.host.advance(by);
    bank.settle();
}

#[test]
fn schedule_returns_the_command_id_and_when_it_is_due_to_cancel_it_by() {
    let bank = Bank::new(None);
    let host = &bank.host;
    let before = host.now();
    let receipt = host
        .schedule(deposit("a-9", 1), Duration::from_hours(1))
        .unwrap();
    assert_eq!(receipt.at, before + Duration::from_hours(1));
    host.unschedule(&Account::at("a-9"), &receipt.command_id)
        .unwrap();
    let at = Timestamp::parse("2030-01-01T00:00:00Z").unwrap();
    let fixed = host
        .schedule(deposit("a-9", 1), Due::at(at).id("x"))
        .unwrap();
    assert_eq!(
        fixed,
        ScheduleReceipt {
            command_id: "x".into(),
            at
        }
    );
}

#[test]
fn a_schedules_id_is_its_own_a_command_sent_under_the_same_id_does_not_stop_it() {
    let bank = Bank::new(None);
    let host = &bank.host;
    host.send_with(deposit("a-6", 10), SendOptions::id("x"))
        .unwrap();
    let due = Due::after(Duration::from_millis(20)).id("x");
    host.schedule(deposit("a-6", 1), due).unwrap();
    wait(&bank, Duration::from_millis(20));
    assert_eq!(balance(&bank, "a-6"), 11);
}

#[test]
fn unscheduling_again_fails_with_already_cancelled_until_it_is_scheduled_again() {
    let bank = Bank::new(None);
    let host = &bank.host;
    let a7 = Account::at("a-7");
    let later = || Due::after(Duration::from_hours(1)).id("x");
    host.schedule(deposit("a-7", 1), later()).unwrap();
    host.unschedule(&a7, "x").unwrap();
    assert_eq!(
        host.unschedule(&a7, "x"),
        Err(refused(UnscheduleErrorKind::AlreadyCancelled, "a-7", "x"))
    );
    host.schedule(deposit("a-7", 1), later()).unwrap();
    host.unschedule(&a7, "x").unwrap();
}

#[test]
fn unscheduling_an_id_that_was_never_scheduled_fails_with_not_scheduled() {
    let bank = Bank::new(None);
    let error = bank
        .host
        .unschedule(&Account::at("a-8"), "never")
        .unwrap_err();
    assert_eq!(
        error,
        refused(UnscheduleErrorKind::NotScheduled, "a-8", "never")
    );
    assert_eq!(
        error.to_string(),
        "NotScheduled: the command under never on Account/a-8 was never scheduled"
    );
}

#[test]
fn scheduling_again_after_the_command_ran_arms_it_again() {
    let bank = Bank::new(None);
    let host = &bank.host;
    let a10 = Account::at("a-10");
    host.schedule(
        deposit("a-10", 1),
        Due::after(Duration::from_millis(20)).id("x"),
    )
    .unwrap();
    wait(&bank, Duration::from_millis(20));
    assert_eq!(balance(&bank, "a-10"), 1);
    assert_eq!(
        host.unschedule(&a10, "x"),
        Err(refused(UnscheduleErrorKind::AlreadyExecuted, "a-10", "x"))
    );
    let receipt = host
        .schedule(
            deposit("a-10", 1),
            Due::after(Duration::from_hours(1)).id("x"),
        )
        .unwrap();
    assert_eq!(receipt.command_id, "x");
    // The new one is pending: it can be cancelled.
    host.unschedule(&a10, "x").unwrap();
}

// Upstream's lagging clock: the platform's `now` lags the timer's sleep, so
// the sleep can end before the command is due. A host has one clock, which
// its embedder moves: a command fires on the settle after the clock
// reaches it, and on none before.
#[test]
fn a_timer_fires_once_the_clock_reaches_it_and_not_before() {
    let bank = Bank::new(None);
    let host = &bank.host;
    let receipt = host
        .schedule(
            deposit("a-13", 1),
            Due::after(Duration::from_secs(1)).id("x"),
        )
        .unwrap();
    assert_eq!(host.next_wake(), Some(receipt.at));
    wait(&bank, Duration::from_millis(999));
    assert_eq!(balance(&bank, "a-13"), 0);
    // Moving the clock fires nothing by itself.
    host.advance(Duration::from_millis(1));
    assert_eq!(balance(&bank, "a-13"), 0);
    bank.settle();
    assert_eq!(balance(&bank, "a-13"), 1);
    assert_eq!(host.next_wake(), None);
}

#[test]
fn the_clock_only_moves_forward() {
    let host = Bank::new(None).host;
    let now = host.now();
    let earlier = Timestamp::parse("2025-12-31T23:59:59Z").unwrap();
    let error = host.set_clock(earlier).unwrap_err();
    assert_eq!(
        error.to_string(),
        "the clock cannot move back, from 2026-01-01T00:00:00.000Z to 2025-12-31T23:59:59.000Z"
    );
    host.set_clock(now + Duration::from_secs(1)).unwrap();
    assert_eq!(host.now(), now + Duration::from_secs(1));
}
