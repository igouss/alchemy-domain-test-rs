//! Scheduled commands by id: upstream's Schedule.test.ts, in Rust.

use alchemy_domain_test::effects::{Due, UnscheduleError, UnscheduleErrorKind};
use alchemy_domain_test::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

// A hold that expires an hour after it is placed, unless it is released first.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum HoldEvent {
    HoldPlaced,
    HoldReleased,
    HoldExpired,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Message)]
pub enum HoldStatus {
    #[default]
    None,
    Held,
    Released,
    Expired,
}

#[derive(Debug)]
pub struct Hold;
impl Aggregate for Hold {
    const NAME: &'static str = "Hold";
    type State = HoldStatus;
    type Event = HoldEvent;
    type Commands = (PlaceHold, ReleaseHold, ExpireHold);
    fn evolve(_: HoldStatus, event: &HoldEvent, _: &Envelope<'_>) -> HoldStatus {
        match event {
            HoldEvent::HoldPlaced => HoldStatus::Held,
            HoldEvent::HoldReleased => HoldStatus::Released,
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
hold_command!(ReleaseHold, HoldReleased);
// Records the expiry with no guard on state: only cancelling the schedule
// keeps a released hold from expiring.
hold_command!(ExpireHold, HoldExpired);

fn expiry_of(id: &str) -> String {
    format!("expire:{id}")
}

/// An unschedule of a hold's expiry that failed so.
fn expiry(kind: UnscheduleErrorKind, id: &str) -> UnscheduleError {
    UnscheduleError {
        kind,
        stream: Hold::at(id).stream(),
        command_id: expiry_of(id),
    }
}

/// What each `unschedule` answered, in a run's `Resources`.
#[derive(Debug, Default)]
pub struct Unscheduled(RefCell<Vec<Result<(), UnscheduleError>>>);

#[derive(Debug)]
pub struct HoldDeadline(Rc<Unscheduled>);
impl Policy for HoldDeadline {
    const NAME: &'static str = "HoldDeadline";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Hold>();
    }
}

impl Reacts<Hold> for HoldDeadline {
    async fn react(&self, cx: Effects, trigger: Trigger<Hold>) {
        let id = trigger.source.id();
        match trigger.event {
            HoldEvent::HoldPlaced => {
                let receipt = cx
                    .schedule(
                        ExpireHold { id: id.into() },
                        Due::after(Duration::from_hours(1)).id(expiry_of(id)),
                    )
                    .await;
                assert_eq!(receipt.command_id, expiry_of(id));
                assert_eq!(receipt.at, trigger.at + Duration::from_hours(1));
            }
            HoldEvent::HoldReleased => {
                self.0
                    .0
                    .borrow_mut()
                    .push(cx.unschedule(&trigger.source, &expiry_of(id)));
            }
            HoldEvent::HoldExpired => {}
        }
    }
}

fn holds() -> Story {
    Story::new(
        Model::builder("Holds")
            .aggregate::<Hold>()
            .policy_with(|resources| HoldDeadline(resources.shared()))
            .build()
            .unwrap(),
    )
}

fn at(text: &str) -> Timestamp {
    Timestamp::parse(text).unwrap()
}

#[test]
fn a_scheduled_command_fires_when_it_is_due() {
    let h1 = Hold::at("h-1");
    holds()
        .scenario()
        .clock(at("2026-01-01T00:00:00Z"))
        .when(PlaceHold { id: "h-1".into() })
        .then(&h1, [HoldEvent::HoldPlaced])
        .clock(at("2026-01-01T01:00:00Z"))
        .then(&h1, [HoldEvent::HoldExpired])
        .check();
}

#[test]
fn an_unscheduled_command_never_fires() {
    let h1 = Hold::at("h-1");
    holds()
        .scenario()
        .clock(at("2026-01-01T00:00:00Z"))
        .when(PlaceHold { id: "h-1".into() })
        .when(ReleaseHold { id: "h-1".into() })
        .then(&h1, [HoldEvent::HoldPlaced, HoldEvent::HoldReleased])
        .clock(at("2026-01-01T02:00:00Z"))
        .then_nothing(&h1)
        .state(&h1, HoldStatus::Released)
        .resource::<Unscheduled>(|unscheduled| *unscheduled.0.borrow() == [Ok(())])
        .check();
}

#[test]
fn unscheduling_cancels_only_that_instance_s_command() {
    let (h1, h2) = (Hold::at("h-1"), Hold::at("h-2"));
    holds()
        .scenario()
        .clock(at("2026-01-01T00:00:00Z"))
        .when(PlaceHold { id: "h-1".into() })
        .when(PlaceHold { id: "h-2".into() })
        .when(ReleaseHold { id: "h-1".into() })
        .then(&h1, [HoldEvent::HoldPlaced, HoldEvent::HoldReleased])
        .then(&h2, [HoldEvent::HoldPlaced])
        .clock(at("2026-01-01T01:00:00Z"))
        .then_nothing(&h1)
        .then(&h2, [HoldEvent::HoldExpired])
        .check();
}

#[test]
fn a_release_after_the_command_fired_is_still_recorded_and_unscheduling_says_it_ran() {
    let h1 = Hold::at("h-1");
    holds()
        .scenario()
        .clock(at("2026-01-01T00:00:00Z"))
        .when(PlaceHold { id: "h-1".into() })
        .clock(at("2026-01-01T01:00:00Z"))
        .then(&h1, [HoldEvent::HoldPlaced, HoldEvent::HoldExpired])
        .when(ReleaseHold { id: "h-1".into() })
        .then(&h1, [HoldEvent::HoldReleased])
        .resource::<Unscheduled>(|unscheduled| {
            *unscheduled.0.borrow() == [Err(expiry(UnscheduleErrorKind::AlreadyExecuted, "h-1"))]
        })
        .check();
}

#[test]
fn unscheduling_twice_or_what_was_never_scheduled_fails() {
    let h1 = Hold::at("h-1");
    holds()
        .scenario()
        // never placed: nothing scheduled
        .when(ReleaseHold { id: "h-1".into() })
        .when(PlaceHold { id: "h-1".into() })
        .when(ReleaseHold { id: "h-1".into() })
        .when(ReleaseHold { id: "h-1".into() })
        .then(
            &h1,
            [
                HoldEvent::HoldReleased,
                HoldEvent::HoldPlaced,
                HoldEvent::HoldReleased,
                HoldEvent::HoldReleased,
            ],
        )
        .resource::<Unscheduled>(|unscheduled| {
            *unscheduled.0.borrow()
                == [
                    Err(expiry(UnscheduleErrorKind::NotScheduled, "h-1")),
                    Ok(()),
                    Err(expiry(UnscheduleErrorKind::AlreadyCancelled, "h-1")),
                ]
        })
        .check();
}

// A ticket that stalls an hour after it opens or resumes, unless it is paused.
// The stall timer keeps one id per ticket, so it fires as a stale no-op while
// the ticket is paused, then is armed again under that id on resume.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum TicketEvent {
    TicketOpened,
    TicketPaused,
    TicketResumed,
    TicketStalled,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Message)]
pub enum TicketStatus {
    #[default]
    None,
    Open,
    Paused,
    Stalled,
}

#[derive(Debug)]
pub struct Ticket;
impl Aggregate for Ticket {
    const NAME: &'static str = "Ticket";
    type State = TicketStatus;
    type Event = TicketEvent;
    type Commands = (OpenTicket, PauseTicket, ResumeTicket, MarkStalled);
    fn evolve(_: TicketStatus, event: &TicketEvent, _: &Envelope<'_>) -> TicketStatus {
        match event {
            TicketEvent::TicketOpened | TicketEvent::TicketResumed => TicketStatus::Open,
            TicketEvent::TicketPaused => TicketStatus::Paused,
            TicketEvent::TicketStalled => TicketStatus::Stalled,
        }
    }
}

macro_rules! ticket_command {
    ($name:ident, |$state:ident| $decide:expr) => {
        #[derive(Clone, Debug, PartialEq, Message)]
        pub struct $name {
            pub id: String,
        }
        impl Command for $name {
            const NAME: &'static str = stringify!($name);
            type Rejection = Never;
            type Reply = ();
        }
        impl Handles<$name> for Ticket {
            fn target(command: &$name) -> String {
                command.id.clone()
            }
            fn decide(
                $state: &TicketStatus,
                _: &$name,
                _: &Cx<'_>,
            ) -> Result<Vec<TicketEvent>, Never> {
                Ok($decide)
            }
            fn reply(_: &TicketStatus, _: &$name) {}
        }
    };
}
ticket_command!(OpenTicket, |_s| vec![TicketEvent::TicketOpened]);
ticket_command!(PauseTicket, |_s| vec![TicketEvent::TicketPaused]);
ticket_command!(ResumeTicket, |_s| vec![TicketEvent::TicketResumed]);
// Records the stall only on an open ticket; on a paused one it records nothing.
ticket_command!(MarkStalled, |s| if *s == TicketStatus::Open {
    vec![TicketEvent::TicketStalled]
} else {
    vec![]
});

/// Arms the stall timer under `stall:<id>`.
#[derive(Debug, Default)]
pub struct StallTimer;
impl Policy for StallTimer {
    const NAME: &'static str = "StallTimer";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Ticket>();
    }
}

impl Reacts<Ticket> for StallTimer {
    fn reacts_to(event: &TicketEvent) -> bool {
        matches!(
            event,
            TicketEvent::TicketOpened | TicketEvent::TicketResumed
        )
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Ticket>) {
        let id = trigger.source.id();
        cx.schedule(
            MarkStalled { id: id.into() },
            Due::after(Duration::from_hours(1)).id(format!("stall:{id}")),
        )
        .await;
    }
}

fn tickets() -> Story {
    Story::new(
        Model::builder("Tickets")
            .aggregate::<Ticket>()
            .policy::<StallTimer>()
            .build()
            .unwrap(),
    )
}

#[test]
fn a_timer_that_fired_as_a_no_op_fires_again_once_armed_again() {
    let t1 = Ticket::at("t-1");
    tickets()
        .scenario()
        .clock(at("2026-01-01T00:00:00Z"))
        .when(OpenTicket { id: "t-1".into() })
        .clock(at("2026-01-01T00:30:00Z"))
        .when(PauseTicket { id: "t-1".into() })
        .clock(at("2026-01-01T01:00:00Z"))
        .then(&t1, [TicketEvent::TicketOpened, TicketEvent::TicketPaused])
        .when(ResumeTicket { id: "t-1".into() })
        .then(&t1, [TicketEvent::TicketResumed])
        .clock(at("2026-01-01T02:00:00Z"))
        .then(&t1, [TicketEvent::TicketStalled])
        .check();
}

#[test]
fn a_pending_timer_is_replaced_not_doubled() {
    let t1 = Ticket::at("t-1");
    tickets()
        .scenario()
        .clock(at("2026-01-01T00:00:00Z"))
        .when(OpenTicket { id: "t-1".into() })
        .clock(at("2026-01-01T00:30:00Z"))
        .when(PauseTicket { id: "t-1".into() })
        .when(ResumeTicket { id: "t-1".into() })
        .then(
            &t1,
            [
                TicketEvent::TicketOpened,
                TicketEvent::TicketPaused,
                TicketEvent::TicketResumed,
            ],
        )
        // the first timer was due at 01:00; resuming replaced it with one due at 01:30
        .clock(at("2026-01-01T01:00:00Z"))
        .then_nothing(&t1)
        .clock(at("2026-01-01T01:30:00Z"))
        .then(&t1, [TicketEvent::TicketStalled])
        .check();
}

/// Without an id, each schedule is its own: two never replace each other.
#[derive(Debug, Default)]
pub struct TwoReminders;
impl Policy for TwoReminders {
    const NAME: &'static str = "TwoReminders";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Ticket>();
    }
}

impl Reacts<Ticket> for TwoReminders {
    fn reacts_to(event: &TicketEvent) -> bool {
        *event == TicketEvent::TicketOpened
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Ticket>) {
        let id = trigger.source.id();
        let first = cx
            .schedule(ResumeTicket { id: id.into() }, Duration::from_hours(1))
            .await;
        let second = cx
            .schedule(
                ResumeTicket { id: id.into() },
                trigger.at + Duration::from_hours(2),
            )
            .await;
        assert_ne!(first.command_id, second.command_id);
    }
}

#[test]
fn schedules_without_an_id_never_replace_each_other() {
    let t1 = Ticket::at("t-1");
    let model = Model::builder("Reminders")
        .aggregate::<Ticket>()
        .policy::<TwoReminders>()
        .build()
        .unwrap();
    Story::new(model)
        .scenario()
        .clock(at("2026-01-01T00:00:00Z"))
        .when(OpenTicket { id: "t-1".into() })
        .then(&t1, [TicketEvent::TicketOpened])
        .advance(Duration::from_hours(1))
        .then(&t1, [TicketEvent::TicketResumed])
        .advance(Duration::from_hours(1))
        .then(&t1, [TicketEvent::TicketResumed])
        .advance(Duration::from_hours(1))
        .then_nothing(&t1)
        .check();
}
