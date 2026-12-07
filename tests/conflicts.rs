//! Which orders of concurrent work a story explores: a unit is tried first
//! where it conflicts with one let ahead of it, one writing what the other
//! reads or writes (src/runtime/access.rs). Units are known by where they
//! came from, not by how a report shows them.

use alchemy_domain_test::effects::Due;
use alchemy_domain_test::model::ModelBuilder;
use alchemy_domain_test::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// Starts everything: each policy reacts to `Went`.
#[derive(Debug)]
pub struct Start;
#[derive(Clone, Debug, PartialEq, Message)]
pub enum StartEvent {
    Went,
}
impl Aggregate for Start {
    const NAME: &'static str = "Start";
    type State = ();
    type Event = StartEvent;
    type Commands = Go;
    fn evolve((): (), _: &StartEvent, _: &Envelope<'_>) {}
}
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Go;
impl Command for Go {
    const NAME: &'static str = "Go";
    type Rejection = Never;
    type Reply = ();
}
impl Handles<Go> for Start {
    fn target(_: &Go) -> String {
        "s".into()
    }
    fn decide((): &(), _: &Go, _: &Cx<'_>) -> Result<Vec<StartEvent>, Never> {
        Ok(vec![StartEvent::Went])
    }
    fn reply((): &(), _: &Go) {}
}

/// A door: closing it shuts out knocks.
#[derive(Debug)]
pub struct Door;
#[derive(Clone, Debug, PartialEq, Message)]
pub enum DoorEvent {
    Closed,
    Knocked,
}
impl Aggregate for Door {
    const NAME: &'static str = "Door";
    type State = bool;
    type Event = DoorEvent;
    type Commands = (Close, Knock);
    fn evolve(closed: bool, event: &DoorEvent, _: &Envelope<'_>) -> bool {
        closed || *event == DoorEvent::Closed
    }
}
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Close;
impl Command for Close {
    const NAME: &'static str = "Close";
    type Rejection = Never;
    type Reply = ();
}
impl Handles<Close> for Door {
    fn target(_: &Close) -> String {
        "d".into()
    }
    fn decide(_: &bool, _: &Close, _: &Cx<'_>) -> Result<Vec<DoorEvent>, Never> {
        Ok(vec![DoorEvent::Closed])
    }
    fn reply(_: &bool, _: &Close) {}
}
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Knock;
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Shut;
impl Command for Knock {
    const NAME: &'static str = "Knock";
    type Rejection = Shut;
    type Reply = ();
}
impl Handles<Knock> for Door {
    fn target(_: &Knock) -> String {
        "d".into()
    }
    fn decide(closed: &bool, _: &Knock, _: &Cx<'_>) -> Result<Vec<DoorEvent>, Shut> {
        if *closed {
            Err(Shut)
        } else {
            Ok(vec![DoorEvent::Knocked])
        }
    }
    fn reply(_: &bool, _: &Knock) {}
}

/// Logs: what policies note down.
#[derive(Debug)]
pub struct Log;
#[derive(Clone, Debug, PartialEq, Message)]
pub enum LogEvent {
    Noted(String),
}
impl Aggregate for Log {
    const NAME: &'static str = "Log";
    type State = ();
    type Event = LogEvent;
    type Commands = Note;
    fn evolve((): (), _: &LogEvent, _: &Envelope<'_>) {}
}
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Note {
    pub log: &'static str,
    pub text: String,
}
impl Command for Note {
    const NAME: &'static str = "Note";
    type Rejection = Never;
    type Reply = ();
}
impl Handles<Note> for Log {
    fn target(command: &Note) -> String {
        command.log.to_string()
    }
    fn decide((): &(), note: &Note, _: &Cx<'_>) -> Result<Vec<LogEvent>, Never> {
        Ok(vec![LogEvent::Noted(note.text.clone())])
    }
    fn reply((): &(), _: &Note) {}
}

/// A policy on `Went` that does `$body` with its `Effects`.
macro_rules! on_went {
    ($name:ident, |$cx:ident| $body:expr) => {
        #[derive(Debug, Default)]
        pub struct $name;
        impl Policy for $name {
            const NAME: &'static str = stringify!($name);
            fn sources(sources: &mut PolicySources<Self>) {
                sources.from::<Start>();
            }
        }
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
    let closed = cx.state(&Door::at("d"));
    let _ = cx
        .send(Note {
            log: "l",
            text: format!("closed: {closed}"),
        })
        .await;
});
on_went!(PeekAgain, |cx| {
    let closed = cx.state(&Door::at("d"));
    let _ = cx
        .send(Note {
            log: "m",
            text: format!("closed: {closed}"),
        })
        .await;
});
// Opens a value sealed for "p", and notes what it found.
on_went!(OpenSealed, |cx| {
    let opened = cx.open(&cx.seal("p", 1));
    let _ = cx
        .send(Note {
            log: "l",
            text: format!("{opened:?}"),
        })
        .await;
});
// Shreds "p"'s key: it commits nothing.
on_went!(ShredP, |cx| {
    cx.shred("p").await;
});

/// What a saga run waits for.
#[derive(Debug)]
pub struct Ping;
impl Signal for Ping {
    const NAME: &'static str = "Ping";
    type Value = String;
}

/// Waits for a ping, and notes it.
#[derive(Debug, Default)]
pub struct Listen;
impl Saga for Listen {
    const NAME: &'static str = "Listen";
    type Input = ();
    type Output = ();
    type Rejection = Never;
    async fn run(&self, cx: Effects, _: String, (): ()) -> Result<(), Never> {
        let ping = cx.wait::<Ping>().await;
        let _ = cx
            .send(Note {
                log: "l",
                text: ping,
            })
            .await;
        Ok(())
    }
}
// Two policies ping one run, each with its own text: neither commits anything.
on_went!(PingA, |cx| {
    cx.saga::<Listen>("k").await.signal::<Ping>("a".into());
});
on_went!(PingB, |cx| {
    cx.saga::<Listen>("k").await.signal::<Ping>("b".into());
});

/// Schedules two notes on one log, alike but for their text, due together.
#[derive(Debug, Default)]
pub struct Remind;
impl Policy for Remind {
    const NAME: &'static str = "Remind";
    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Start>();
    }
}
impl Reacts<Start> for Remind {
    async fn react(&self, cx: Effects, _: Trigger<Start>) {
        for text in ["a", "b"] {
            cx.schedule(
                Note {
                    log: "l",
                    text: text.into(),
                },
                Due::after(Duration::from_hours(1)),
            )
            .await;
        }
    }
}

fn story(model: ModelBuilder) -> Story {
    Story::new(
        model
            .aggregate::<Start>()
            .aggregate::<Door>()
            .aggregate::<Log>()
            .build()
            .unwrap(),
    )
}

fn noted(text: &str) -> LogEvent {
    LogEvent::Noted(text.into())
}

#[test]
fn a_unit_that_reads_what_another_writes_runs_first_in_another_order() {
    // PeekDoor writes only the log, CloseDoor only the door: upstream, which
    // counts only what each commits to, runs them in one order.
    let failure = story(
        Model::builder("Conflicts")
            .policy::<CloseDoor>()
            .policy::<PeekDoor>(),
    )
    .scenario()
    .when(Go)
    .then(&Start::at("s"), [StartEvent::Went])
    .then(&Door::at("d"), [DoorEvent::Closed])
    .then(&Log::at("l"), [noted("closed: true")])
    .outcome()
    .expect_err("the peek can run before the door closes");
    assert_eq!(
        failure.reason(),
        "Then: on Log/l\n  expected [Noted(\"closed: true\")]\n  actual   [Noted(\"closed: false\")]\n  in another order of concurrent work: policy PeekDoor ← Went (Start/s#1) ran before policy CloseDoor ← Went (Start/s#1)"
    );
    assert_eq!(
        failure.to_string(),
        [
            "Then: on Log/l",
            "  expected [Noted(\"closed: true\")]",
            "  actual   [Noted(\"closed: false\")]",
            "  in another order of concurrent work: policy PeekDoor ← Went (Start/s#1) ran before policy CloseDoor ← Went (Start/s#1)",
            "",
            "  ✓ 1 When       Go",
            "  ✓ 2 Then       Start/s: Went",
            "  ✓ 3 Then       Door/d: Closed",
            "  ✗ 4 Then       Log/l: expected Noted(\"closed: true\")",
            "                        got      Noted(\"closed: false\")",
            "  events so far",
            "    Start/s: Went",
            "    Door/d: Closed",
            "    Log/l: Noted",
        ]
        .join("\n")
    );
}

#[test]
fn a_command_refused_in_one_order_is_accepted_in_another() {
    // The knock, refused once the door is closed, commits nothing: upstream
    // does not try it first. Deciding it reads the door, which the close writes.
    let failure = story(
        Model::builder("Conflicts")
            .policy::<CloseDoor>()
            .policy::<KnockDoor>(),
    )
    .scenario()
    .when(Go)
    .then(&Start::at("s"), [StartEvent::Went])
    .then(&Door::at("d"), [DoorEvent::Closed])
    .outcome()
    .expect_err("the knock can come before the door closes");
    assert_eq!(
        failure.reason(),
        "Then: on Door/d\n  expected [Closed]\n  actual   [Knocked, Closed]\n  in another order of concurrent work: policy KnockDoor ← Went (Start/s#1) ran before policy CloseDoor ← Went (Start/s#1)"
    );
}

#[test]
fn units_that_only_read_the_same_stream_commute() {
    let orders = Rc::new(Cell::new(0));
    let counted = orders.clone();
    story(
        Model::builder("Conflicts")
            .policy::<PeekDoor>()
            .policy::<PeekAgain>(),
    )
    .scenario()
    .when(Go)
    .then(&Start::at("s"), [StartEvent::Went])
    .then(&Log::at("l"), [noted("closed: false")])
    .then(&Log::at("m"), [noted("closed: false")])
    .state_is(&Door::at("d"), move |_| {
        counted.set(counted.get() + 1);
        true
    })
    .check();
    assert_eq!(orders.get(), 1, "one order covers two readers");
}

#[test]
fn two_schedules_alike_but_for_their_command_are_each_tried_first() {
    let at = |text| Timestamp::parse(text).unwrap();
    let scheduled = || {
        story(Model::builder("Conflicts").policy::<Remind>())
            .scenario()
            .when(Go)
            .then(&Start::at("s"), [StartEvent::Went])
            .clock(at("2026-01-01T01:00:00Z"))
    };
    scheduled()
        .then(&Log::at("l"), [any_order([noted("a"), noted("b")])])
        .check();
    let failure = scheduled()
        .then(&Log::at("l"), [noted("a"), noted("b")])
        .outcome()
        .expect_err("the second schedule can fire first");
    assert_eq!(failure.order().len(), 1, "{failure}");
    assert_eq!(
        failure.order()[0],
        "scheduled Note (Log/l) as policy Remind ← Went (Start/s#1):2 ran before scheduled Note (Log/l) as policy Remind ← Went (Start/s#1):1"
    );
}

#[test]
fn a_shred_and_an_open_of_one_subject_run_both_ways() {
    let failure = story(
        Model::builder("Conflicts")
            .policy::<OpenSealed>()
            .policy::<ShredP>(),
    )
    .scenario()
    .when(Go)
    .then(&Start::at("s"), [StartEvent::Went])
    .then(&Log::at("l"), [noted("Some(1)")])
    .outcome()
    .expect_err("the key can be shredded before the value opens");
    assert_eq!(
        failure.reason(),
        "Then: on Log/l\n  expected [Noted(\"Some(1)\")]\n  actual   [Noted(\"None\")]\n  in another order of concurrent work: policy ShredP ← Went (Start/s#1) ran before policy OpenSealed ← Went (Start/s#1)"
    );
}

#[test]
fn a_signal_and_the_run_waiting_for_it_run_both_ways() {
    let failure = story(
        Model::builder("Conflicts")
            .policy::<PingA>()
            .policy::<PingB>()
            .saga::<Listen>(),
    )
    .scenario()
    .start::<Listen>("k", ())
    .when(Go)
    .then(&Start::at("s"), [StartEvent::Went])
    .then(&Log::at("l"), [noted("b")])
    .saga::<Listen>("k", SagaStatus::Completed(()))
    .outcome()
    .expect_err("the run can take the first ping before the second comes");
    // The run, woken by PingA's ping, reads it before PingB pings.
    assert_eq!(
        failure.reason(),
        "Then: on Log/l\n  expected [Noted(\"b\")]\n  actual   [Noted(\"a\")]\n  in another order of concurrent work: saga Listen/k ran before policy PingB ← Went (Start/s#1)"
    );
    assert_eq!(
        failure.to_string(),
        [
            "Then: on Log/l",
            "  expected [Noted(\"b\")]",
            "  actual   [Noted(\"a\")]",
            "  in another order of concurrent work: saga Listen/k ran before policy PingB ← Went (Start/s#1)",
            "",
            "  ✓ 1 Start      Listen \"k\"",
            "  ✓ 2 When       Go",
            "  ✓ 3 Then       Start/s: Went",
            "  ✗ 4 Then       Log/l: expected Noted(\"b\")",
            "                        got      Noted(\"a\")",
            "    5 Saga       Listen \"k\": Completed",
            "  events so far",
            "    Start/s: Went",
            "    Log/l: Noted",
        ]
        .join("\n")
    );
}
