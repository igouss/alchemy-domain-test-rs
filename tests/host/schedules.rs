//! Scheduling on a host: upstream's Schedule.test.ts, its live tests (on
//! the `InMemory` platform's client) and its lagging-clock one. Its `Hold`
//! model, without the deadline policy none of these tests use.

use alchemy_domain_test::host::{
    Due, Host, ScheduleReceipt, SendOptions, UnscheduleError, Unscheduled, block_on,
};
use alchemy_domain_test::prelude::*;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum HoldEvent {
    HoldPlaced,
    HoldExpired,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Message)]
pub enum HoldStatus {
    #[default]
    None,
    Held,
    Expired,
}

pub struct Hold;
impl Aggregate for Hold {
    const NAME: &'static str = "Hold";
    type State = HoldStatus;
    type Event = HoldEvent;
    type Commands = (PlaceHold, ExpireHold);
    fn evolve(_: HoldStatus, event: &HoldEvent, _: &Envelope<'_>) -> HoldStatus {
        match event {
            HoldEvent::HoldPlaced => HoldStatus::Held,
            HoldEvent::HoldExpired => HoldStatus::Expired,
        }
    }
}

macro_rules! hold_command {
    ($name:ident, $event:ident) => {
        #[derive(Clone, Debug, PartialEq, Message)]
        pub struct $name {
            pub id: String,
        }
        impl Command for $name {
            const NAME: &'static str = stringify!($name);
            type Rejection = Never;
            type Reply = ();
        }
        impl Handles<$name> for Hold {
            fn target(command: &$name) -> String {
                command.id.clone()
            }
            fn decide(_: &HoldStatus, _: &$name, _: &Cx<'_>) -> Result<Vec<HoldEvent>, Never> {
                Ok(vec![HoldEvent::$event])
            }
            fn reply(_: &HoldStatus, _: &$name) {}
        }
    };
}
hold_command!(PlaceHold, HoldPlaced);
// Records the expiry with no guard on state: only cancelling the schedule
// keeps it from expiring.
hold_command!(ExpireHold, HoldExpired);

fn holds() -> Host {
    let model = Model::builder("Holds").aggregate::<Hold>().build().unwrap();
    Host::builder(model).build().unwrap()
}

fn expire(id: &str) -> ExpireHold {
    ExpireHold { id: id.into() }
}

fn status(host: &Host, id: &str) -> HoldStatus {
    host.state(&Hold::at(id))
}

/// What an unschedule of the hold `id` under `command_id` names when it fails.
fn named(id: &str, command_id: &str) -> Unscheduled {
    Unscheduled {
        aggregate: "Hold".into(),
        id: id.into(),
        command_id: command_id.into(),
    }
}

fn settle(host: &Host) {
    block_on(host.settle()).unwrap();
}

/// Let the clock run on by `by`, and what falls due fire.
fn wait(host: &Host, by: Duration) {
    host.advance(by);
    settle(host);
}

#[test]
fn an_unscheduled_command_never_fires() {
    let host = holds();
    let soon = || Due::after(Duration::from_millis(20)).id("x");
    host.schedule(expire("h-3"), soon()).unwrap();
    host.schedule(expire("h-4"), soon()).unwrap();
    host.unschedule(&Hold::at("h-3"), "x").unwrap();
    wait(&host, Duration::from_millis(20));
    // Once h-4's has run, h-3's would have too.
    assert_eq!(status(&host, "h-4"), HoldStatus::Expired);
    assert_eq!(status(&host, "h-3"), HoldStatus::None);
}

#[test]
fn schedule_returns_the_command_id_and_when_it_is_due_to_cancel_it_by() {
    let host = holds();
    let before = host.now();
    let receipt = host
        .schedule(expire("h-9"), Duration::from_hours(1))
        .unwrap();
    assert_eq!(receipt.at, before + Duration::from_hours(1));
    host.unschedule(&Hold::at("h-9"), &receipt.command_id)
        .unwrap();
    let at = Timestamp::parse("2030-01-01T00:00:00Z").unwrap();
    let fixed = host.schedule(expire("h-9"), Due::at(at).id("x")).unwrap();
    assert_eq!(
        fixed,
        ScheduleReceipt {
            command_id: "x".into(),
            at
        }
    );
}

#[test]
fn unscheduling_a_command_that_ran_fails_with_already_executed() {
    let host = holds();
    let due = Due::after(Duration::from_millis(20)).id("x");
    host.schedule(expire("h-5"), due).unwrap();
    wait(&host, Duration::from_millis(20));
    assert_eq!(status(&host, "h-5"), HoldStatus::Expired);
    assert_eq!(
        host.unschedule(&Hold::at("h-5"), "x"),
        Err(UnscheduleError::AlreadyExecuted(named("h-5", "x")))
    );
}

#[test]
fn a_schedules_id_is_its_own_a_command_sent_under_the_same_id_does_not_stop_it() {
    let host = holds();
    let place = PlaceHold { id: "h-6".into() };
    host.send_with(place, SendOptions::id("x")).unwrap();
    let due = Due::after(Duration::from_millis(20)).id("x");
    host.schedule(expire("h-6"), due).unwrap();
    wait(&host, Duration::from_millis(20));
    assert_eq!(status(&host, "h-6"), HoldStatus::Expired);
}

#[test]
fn unscheduling_again_fails_with_already_cancelled_until_it_is_scheduled_again() {
    let host = holds();
    let h7 = Hold::at("h-7");
    let later = || Due::after(Duration::from_hours(1)).id("x");
    host.schedule(expire("h-7"), later()).unwrap();
    host.unschedule(&h7, "x").unwrap();
    assert_eq!(
        host.unschedule(&h7, "x"),
        Err(UnscheduleError::AlreadyCancelled(named("h-7", "x")))
    );
    host.schedule(expire("h-7"), later()).unwrap();
    host.unschedule(&h7, "x").unwrap();
}

#[test]
fn unscheduling_an_id_that_was_never_scheduled_fails_with_not_scheduled() {
    let host = holds();
    let error = host.unschedule(&Hold::at("h-8"), "never").unwrap_err();
    assert_eq!(error, UnscheduleError::NotScheduled(named("h-8", "never")));
    assert_eq!(
        error.to_string(),
        "NotScheduled: the command under never on Hold/h-8 was never scheduled"
    );
}

#[test]
fn scheduling_again_after_the_command_ran_arms_it_again() {
    let host = holds();
    let h10 = Hold::at("h-10");
    host.schedule(
        expire("h-10"),
        Due::after(Duration::from_millis(20)).id("x"),
    )
    .unwrap();
    wait(&host, Duration::from_millis(20));
    assert_eq!(
        host.unschedule(&h10, "x"),
        Err(UnscheduleError::AlreadyExecuted(named("h-10", "x")))
    );
    let receipt = host
        .schedule(expire("h-10"), Due::after(Duration::from_hours(1)).id("x"))
        .unwrap();
    assert_eq!(receipt.command_id, "x");
    // The new one is pending: it can be cancelled.
    host.unschedule(&h10, "x").unwrap();
}

// Upstream's lagging clock: the platform's `now` lags the timer's sleep, so
// the sleep can end before the command is due. A host has one clock, which
// its embedder moves: a command fires on the settle after the clock
// reaches it, and on none before.
#[test]
fn a_timer_fires_once_the_clock_reaches_it_and_not_before() {
    let host = holds();
    let receipt = host
        .schedule(expire("h-13"), Due::after(Duration::from_secs(1)).id("x"))
        .unwrap();
    assert_eq!(host.next_wake(), Some(receipt.at));
    wait(&host, Duration::from_millis(999));
    assert_eq!(status(&host, "h-13"), HoldStatus::None);
    // Moving the clock fires nothing by itself.
    host.advance(Duration::from_millis(1));
    assert_eq!(status(&host, "h-13"), HoldStatus::None);
    settle(&host);
    assert_eq!(status(&host, "h-13"), HoldStatus::Expired);
    assert_eq!(host.next_wake(), None);
}

#[test]
fn the_clock_only_moves_forward() {
    let host = holds();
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
