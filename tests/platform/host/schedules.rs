//! Scheduling on a host (upstream's Schedule.test.ts live and lagging-clock tests): a schedule's
//! id and due time, unscheduling and its refusals, on the host's clock.

use alchemy_domain_test::effects::{Due, ScheduleReceipt, UnscheduleError};
use alchemy_domain_test::host::{Caller, Host, HostError, SendOptions};
use alchemy_domain_test::{Aggregate, Command, Timestamp, story};
use std::time::Duration;

use super::customers::Account;
use super::{Bank, Deposit};

fn balance(bank: &Bank, id: &str) -> i64 {
    bank.host.state(Account::at(id)).unwrap().balance
}

/// Why an unschedule cancelled nothing.
fn refused(unscheduled: Result<(), HostError>) -> UnscheduleError {
    let Err(HostError::Unscheduled(error)) = unscheduled else {
        panic!("expected nothing cancelled, got {unscheduled:?}");
    };
    error
}

/// Let the clock run on by `by`, and what falls due fire.
fn wait(bank: &Bank, by: Duration) {
    bank.host.advance(by);
    bank.settle();
}

/// Upstream: Schedule.test.ts "an unscheduled command never fires on the real clock"
#[test]
#[story]
fn an_unscheduled_command_never_fires_on_the_host_s_clock() {
    let bank = Bank::new(None);
    let host = &bank.host;
    let soon = || Due::after(Duration::from_millis(20)).id("x");
    host.schedule(Deposit { id: "a-3", amount: 1 }, soon()).unwrap();
    host.schedule(Deposit { id: "a-4", amount: 1 }, soon()).unwrap();
    host.unschedule(Account::at("a-3"), "x").unwrap();
    wait(&bank, Duration::from_millis(20));
    assert_eq!(balance(&bank, "a-4"), 1);
    assert_eq!(balance(&bank, "a-3"), 0);
}

/// Upstream: Schedule.test.ts.
#[test]
#[story]
fn schedule_returns_the_command_id_and_when_it_is_due_to_cancel_it_by() {
    let bank = Bank::new(None);
    let host = &bank.host;
    let before = host.now();
    let receipt = host.schedule(Deposit { id: "a-9", amount: 1 }, Duration::from_hours(1)).unwrap();
    assert_eq!(receipt.at, before + Duration::from_hours(1));
    host.unschedule(Account::at("a-9"), &receipt.command_id).unwrap();
    let at = Timestamp::parse("2030-01-01T00:00:00Z").unwrap();
    let fixed = host.schedule(Deposit { id: "a-9", amount: 1 }, Due::at(at).id("x")).unwrap();
    let ScheduleReceipt { command_id, at: due, .. } = fixed;
    assert_eq!((command_id.as_str(), due), ("x", at));
}

/// Upstream: Schedule.test.ts "a schedule's id is its own: a command sent under the same id doesn't stop it"
#[test]
#[story]
fn a_schedules_id_is_its_own_a_command_sent_under_the_same_id_does_not_stop_it() {
    let bank = Bank::new(None);
    let host = &bank.host;
    host.send_with(Deposit { id: "a-6", amount: 10 }, SendOptions::id("x")).unwrap();
    let due = Due::after(Duration::from_millis(20)).id("x");
    host.schedule(Deposit { id: "a-6", amount: 1 }, due).unwrap();
    wait(&bank, Duration::from_millis(20));
    assert_eq!(balance(&bank, "a-6"), 11);
}

/// Upstream: Schedule.test.ts "unscheduling again fails with `AlreadyCancelled`, until it is scheduled again"
#[test]
#[story]
fn unscheduling_again_fails_with_already_cancelled_until_it_is_scheduled_again() {
    let bank = Bank::new(None);
    let host = &bank.host;
    let a7 = Account::at("a-7");
    let later = || Due::after(Duration::from_hours(1)).id("x");
    host.schedule(Deposit { id: "a-7", amount: 1 }, later()).unwrap();
    host.unschedule(&a7, "x").unwrap();
    assert_eq!(
        refused(host.unschedule(&a7, "x")),
        UnscheduleError::AlreadyCancelled { stream: a7.stream(), command_id: "x".into() }
    );
    host.schedule(Deposit { id: "a-7", amount: 1 }, later()).unwrap();
    host.unschedule(&a7, "x").unwrap();
}

/// Upstream: Schedule.test.ts "unscheduling an id that was never scheduled fails with `NotScheduled`"
#[test]
fn unscheduling_an_id_that_was_never_scheduled_fails_with_not_scheduled() {
    let bank = Bank::new(None);
    let error = refused(bank.host.unschedule(Account::at("a-8"), "never"));
    let a8 = Account::at("a-8").stream();
    assert_eq!(error, UnscheduleError::NotScheduled { stream: a8, command_id: "never".into() });
    assert_eq!(
        error.to_string(),
        "NotScheduled: the command under never on Account/a-8 was never scheduled"
    );
}

/// Upstream: Schedule.test.ts "unscheduling a command that ran fails with `AlreadyExecuted`"
/// Upstream: Schedule.test.ts "scheduling again after the command ran arms it again"
#[test]
#[story]
fn scheduling_again_after_the_command_ran_arms_it_again() {
    let bank = Bank::new(None);
    let host = &bank.host;
    let a10 = Account::at("a-10");
    host.schedule(Deposit { id: "a-10", amount: 1 }, Due::after(Duration::from_millis(20)).id("x"))
        .unwrap();
    wait(&bank, Duration::from_millis(20));
    assert_eq!(balance(&bank, "a-10"), 1);
    assert_eq!(
        refused(host.unschedule(&a10, "x")),
        UnscheduleError::AlreadyExecuted { stream: a10.stream(), command_id: "x".into() }
    );
    let receipt = host
        .schedule(Deposit { id: "a-10", amount: 1 }, Due::after(Duration::from_hours(1)).id("x"))
        .unwrap();
    assert_eq!(receipt.command_id, "x");
    host.unschedule(&a10, "x").unwrap();
}

/// Upstream: Schedule.test.ts "a timer that wakes before it is due sleeps again and fires"
///
/// Differs: a host has one clock, which its embedder moves (see "Running a
/// model outside a story"), so a timer never wakes before it is due.
#[test]
#[story]
fn a_timer_fires_once_the_clock_reaches_it_and_not_before() {
    let bank = Bank::new(None);
    let host = &bank.host;
    let receipt = host
        .schedule(Deposit { id: "a-13", amount: 1 }, Due::after(Duration::from_secs(1)).id("x"))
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

fn schedule_any<C: Command<Context = ()>>(
    host: &Host,
    command: C,
    due: Due,
) -> Result<ScheduleReceipt, HostError> {
    host.schedule(command, due)
}

#[test]
#[story]
fn a_generic_contextless_command_and_schedule_with_caller_both_compile() {
    let bank = Bank::new(None);
    let receipt =
        schedule_any(&bank.host, Deposit { id: "a-20", amount: 3 }, Duration::from_secs(1).into())
            .unwrap();
    assert_eq!(receipt.command_id, "host:1");
    bank.host
        .schedule_with(Deposit { id: "a-20", amount: 4 }, Duration::from_secs(1), &Caller::new())
        .unwrap();
    wait(&bank, Duration::from_secs(1));
    assert_eq!(balance(&bank, "a-20"), 7);
}
