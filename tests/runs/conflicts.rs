//! Which orders of concurrent work a story explores: a unit is tried first where it conflicts
//! with one ahead of it, writing what the other reads or writes; readers commute.

use crate::snapshot::assert_snapshot;
use alchemy_domain_test::aggregate::Ref;
use alchemy_domain_test::effects::Due;
use alchemy_domain_test::model::ModelBuilder;
use alchemy_domain_test::projection::{Projection, Projects};
use alchemy_domain_test::saga::{Executes, Saga, SagaStatus, Signal};
use alchemy_domain_test::story::any_order;
use alchemy_domain_test::stream::StreamWrites;
use alchemy_domain_test::view::To;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Defect, Effects, Envelope, Fold, Handles, InMemory, Message,
    Model, Policy, Reacts, Story, Trigger, story,
};
use std::cell::Cell;
use std::convert::Infallible;
use std::rc::Rc;
use std::time::Duration;

/// Starts everything: each policy reacts to `Went`.
#[derive(Debug, Block)]
pub(crate) struct Start;
#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum StartEvent {
    Went,
}
impl Aggregate for Start {
    type State = ();
    type Event = StartEvent;
    type Commands = Go;
    fn evolve((): (), _: &StartEvent, _: &Envelope<'_>) {}
}
#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct Go;
impl Handles<Go> for Start {
    fn target(_: &Go) -> String {
        "s".into()
    }
    fn decide((): &(), _: &Go, _: &Cx<'_>) -> Result<Vec<StartEvent>, Infallible> {
        Ok(vec![StartEvent::Went])
    }
    fn reply((): &(), _: &Go) {}
}

/// A door: closing it shuts out knocks.
#[derive(Debug, Block)]
pub(crate) struct Door;
#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum DoorEvent {
    Closed,
    Knocked,
}
impl Aggregate for Door {
    type State = bool;
    type Event = DoorEvent;
    type Commands = (Close, Knock);
    fn evolve(closed: bool, event: &DoorEvent, _: &Envelope<'_>) -> bool {
        closed || *event == DoorEvent::Closed
    }
}
#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct Close;
impl Handles<Close> for Door {
    fn target(_: &Close) -> String {
        "d".into()
    }
    fn decide(_: &bool, _: &Close, _: &Cx<'_>) -> Result<Vec<DoorEvent>, Infallible> {
        Ok(vec![DoorEvent::Closed])
    }
    fn reply(_: &bool, _: &Close) {}
}
#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = Shut)]
pub(crate) struct Knock;
#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct Shut;
impl Handles<Knock> for Door {
    fn target(_: &Knock) -> String {
        "d".into()
    }
    fn decide(closed: &bool, _: &Knock, _: &Cx<'_>) -> Result<Vec<DoorEvent>, Shut> {
        if *closed { Err(Shut) } else { Ok(vec![DoorEvent::Knocked]) }
    }
    fn reply(_: &bool, _: &Knock) {}
}

/// Logs: what policies note down.
#[derive(Debug, Block)]
pub(crate) struct Log;
#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum LogEvent {
    Noted(String),
}
impl Aggregate for Log {
    type State = ();
    type Event = LogEvent;
    type Commands = Note;
    fn evolve((): (), _: &LogEvent, _: &Envelope<'_>) {}
}
#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct Note {
    pub log: &'static str,
    pub text: String,
}
impl Handles<Note> for Log {
    fn target(command: &Note) -> String {
        command.log.to_string()
    }
    fn decide((): &(), note: &Note, _: &Cx<'_>) -> Result<Vec<LogEvent>, Infallible> {
        Ok(vec![LogEvent::Noted(note.text.clone())])
    }
    fn reply((): &(), _: &Note) {}
}

/// A policy on `Went` that does `$body` with its `Effects`.
macro_rules! on_went {
    ($name:ident, |$cx:ident| $body:expr) => {
        #[derive(Debug, Default, Policy)]
        #[policy(sources(Start))]
        pub(crate) struct $name;
        impl Reacts<Start> for $name {
            async fn react(&self, $cx: Effects, _: Trigger<Start>) {
                $body
            }
        }
    };
}

on_went!(CloseDoor, |cx| {
    let _ = cx.send(Close).await;
});
on_went!(KnockDoor, |cx| {
    let _ = cx.send(Knock).await;
});
// Notes whether the door was closed: it reads the door, and writes a log.
on_went!(PeekDoor, |cx| {
    let closed = cx.state(&Door::at("d")).await;
    let _ = cx.send(Note { log: "l", text: format!("closed: {closed}") }).await;
});
on_went!(PeekAgain, |cx| {
    let closed = cx.state(&Door::at("d")).await;
    let _ = cx.send(Note { log: "m", text: format!("closed: {closed}") }).await;
});
// Opens a value sealed for "p", and notes what it found.
on_went!(OpenSealed, |cx| {
    let opened = cx.open(&Effects::seal("p", 1));
    let _ = cx.send(Note { log: "l", text: format!("{opened:?}") }).await;
});
// Shreds "p"'s key: it commits nothing.
on_went!(ShredP, |cx| {
    cx.shred("p").await;
});

/// What a saga run waits for.
#[derive(Debug, Signal)]
#[signal(value = String)]
pub(crate) struct Ping;

/// Waits for a ping, and notes it.
#[derive(Debug, Saga)]
pub(crate) struct Listen;

impl Executes<Listen> for Listen {
    async fn run(&self, cx: Effects, _: String, (): ()) -> Result<(), Infallible> {
        let ping = cx.wait(Ping).await;
        let _ = cx.send(Note { log: "l", text: ping }).await;
        Ok(())
    }
}
// Two policies ping one run, each with its own text: neither commits anything.
on_went!(PingA, |cx| {
    cx.saga(Listen, "k").await.signal(Ping, "a".into());
});
on_went!(PingB, |cx| {
    cx.saga(Listen, "k").await.signal(Ping, "b".into());
});

/// Schedules two notes on one log, alike but for their text, due together.
#[derive(Debug, Policy)]
#[policy(sources(Start))]
pub(crate) struct Remind;
impl Reacts<Start> for Remind {
    async fn react(&self, cx: Effects, _: Trigger<Start>) {
        for text in ["a", "b"] {
            cx.schedule(Note { log: "l", text: text.into() }, Due::after(Duration::from_hours(1)))
                .await;
        }
    }
}

fn in_memory(model: ModelBuilder) -> InMemory {
    InMemory::new(model.aggregate(Start).aggregate(Door).aggregate(Log).build().unwrap())
}

#[test]
#[story]
fn a_unit_that_reads_what_another_writes_runs_first_in_another_order() {
    // PeekDoor writes only the log, CloseDoor only the door: upstream, which
    // counts only what each commits to, runs them in one order.
    let failure = Story::new()
        .when(Go)
        .then(&Start::at("s"), [StartEvent::Went])
        .then(&Door::at("d"), [DoorEvent::Closed])
        .then(&Log::at("l"), [LogEvent::Noted("closed: true")])
        .outcome_on(&in_memory(
            Model::builder("Conflicts").policy(|_| CloseDoor).policy(|_| PeekDoor),
        ))
        .expect_err("the peek can run before the door closes");
    assert_eq!(
        failure.reason(),
        "Then: on Log/l\n  expected [Noted(\"closed: true\")]\n  actual   [Noted(\"closed: false\")]\n  in another order of concurrent work: policy PeekDoor ← Went (Start/s#1) ran before policy CloseDoor ← Went (Start/s#1)"
    );
    assert_snapshot!(
        "a_unit_that_reads_what_another_writes_runs_first_in_another_order",
        failure.to_string()
    );
}

#[test]
#[story]
fn a_command_refused_in_one_order_is_accepted_in_another() {
    // The knock, refused once the door is closed, commits nothing: upstream
    // does not try it first. Deciding it reads the door, which the close writes.
    let failure = Story::new()
        .when(Go)
        .then(&Start::at("s"), [StartEvent::Went])
        .then(&Door::at("d"), [DoorEvent::Closed])
        .outcome_on(&in_memory(
            Model::builder("Conflicts").policy(|_| CloseDoor).policy(|_| KnockDoor),
        ))
        .expect_err("the knock can come before the door closes");
    assert_eq!(
        failure.reason(),
        "Then: on Door/d\n  expected [Closed]\n  actual   [Knocked, Closed]\n  in another order of concurrent work: policy KnockDoor ← Went (Start/s#1) ran before policy CloseDoor ← Went (Start/s#1)"
    );
}

#[test]
#[story]
fn units_that_only_read_the_same_stream_commute() {
    let orders = Rc::new(Cell::new(0));
    let counted = orders.clone();
    Story::new()
        .when(Go)
        .then(&Start::at("s"), [StartEvent::Went])
        .then(&Log::at("l"), [LogEvent::Noted("closed: false")])
        .then(&Log::at("m"), [LogEvent::Noted("closed: false")])
        .state_is(&Door::at("d"), move |_| {
            counted.set(counted.get() + 1);
            true
        })
        .check_on(&in_memory(
            Model::builder("Conflicts").policy(|_| PeekDoor).policy(|_| PeekAgain),
        ));
    assert_eq!(orders.get(), 1, "one order covers two readers");
}

#[test]
#[story]
fn two_schedules_alike_but_for_their_command_are_each_tried_first() {
    let scheduled = || {
        Story::new()
            .when(Go)
            .then(&Start::at("s"), [StartEvent::Went])
            .clock("2026-01-01T01:00:00Z")
    };
    scheduled()
        .then(&Log::at("l"), [any_order([LogEvent::Noted("a"), LogEvent::Noted("b")])])
        .check_on(&in_memory(Model::builder("Conflicts").policy(|_| Remind)));
    let failure = scheduled()
        .then(&Log::at("l"), [LogEvent::Noted("a"), LogEvent::Noted("b")])
        .outcome_on(&in_memory(Model::builder("Conflicts").policy(|_| Remind)))
        .expect_err("the second schedule can fire first");
    assert_eq!(failure.order().len(), 1, "{failure}");
    assert_eq!(
        failure.order()[0],
        "scheduled Note (Log/l) as policy Remind ← Went (Start/s#1):2 ran before scheduled Note (Log/l) as policy Remind ← Went (Start/s#1):1"
    );
}

#[test]
#[story]
fn a_shred_and_an_open_of_one_subject_run_both_ways() {
    let failure = Story::new()
        .when(Go)
        .then(&Start::at("s"), [StartEvent::Went])
        .then(&Log::at("l"), [LogEvent::Noted("Some(1)")])
        .outcome_on(&in_memory(
            Model::builder("Conflicts").policy(|_| OpenSealed).policy(|_| ShredP),
        ))
        .expect_err("the key can be shredded before the value opens");
    assert_eq!(
        failure.reason(),
        "Then: on Log/l\n  expected [Noted(\"Some(1)\")]\n  actual   [Noted(\"None\")]\n  in another order of concurrent work: policy ShredP ← Went (Start/s#1) ran before policy OpenSealed ← Went (Start/s#1)"
    );
}

#[test]
#[story]
fn a_signal_and_the_run_waiting_for_it_run_both_ways() {
    let failure = Story::new()
        .start(Listen, "k", ())
        .when(Go)
        .then(&Start::at("s"), [StartEvent::Went])
        .then(&Log::at("l"), [LogEvent::Noted("b")])
        .saga(Listen, "k", SagaStatus::Completed(()))
        .outcome_on(&in_memory(
            Model::builder("Conflicts")
                .policy(|_| PingA)
                .policy(|_| PingB)
                .saga(Listen, |_| Listen),
        ))
        .expect_err("the run can take the first ping before the second comes");
    // The run, woken by PingA's ping, reads it before PingB pings.
    assert_eq!(
        failure.reason(),
        "Then: on Log/l\n  expected [Noted(\"b\")]\n  actual   [Noted(\"a\")]\n  in another order of concurrent work: saga Listen/k ran before policy PingB ← Went (Start/s#1)"
    );
    assert_snapshot!("a_signal_and_the_run_waiting_for_it_run_both_ways", failure.to_string());
}

/// Every note of every log, on one key: a store of its own, no stream.
#[derive(Debug, Projection)]
#[projection(sources(Log))]
pub(crate) struct AllNotes;
impl Projects<Log> for AllNotes {
    fn keys(_: &Ref<Log>, _: &LogEvent, (): &()) -> Vec<To> {
        vec![To::key("all")]
    }
    fn project(&self, _: &Fold<'_, Log>, _: &mut StreamWrites) -> Result<(), Defect> {
        Ok(())
    }
}

#[test]
#[story]
fn a_projection_whose_inputs_meet_on_one_key_adds_no_order() {
    let orders = Rc::new(Cell::new(0));
    let counted = orders.clone();
    Story::new()
        .when(Go)
        .then(&Start::at("s"), [StartEvent::Went])
        .then(&Log::at("l"), [LogEvent::Noted("closed: false")])
        .then(&Log::at("m"), [LogEvent::Noted("closed: false")])
        .state_is(&Door::at("d"), move |_| {
            counted.set(counted.get() + 1);
            true
        })
        .check_on(&in_memory(
            Model::builder("Conflicts")
                .policy(|_| PeekDoor)
                .policy(|_| PeekAgain)
                .projection(|_| AllNotes),
        ));
    assert_eq!(orders.get(), 1, "the projection ordered the readers");
}
