//! Mirrors `test/Walks.test.ts`: every sequence of a few commands is run, and seeded random walks
//! reach a rule that takes more commands to break.

use crate::snapshot::assert_snapshot;
use alchemy_domain_test::story::ScriptStep;
use alchemy_domain_test::verify::{Report, RuleId, Standing};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Handles, InMemory, Message, Model, Policy,
    Reacts, Trigger, Verify, act, rule, story,
};
use std::convert::Infallible;

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(super) struct Rung {
    pub rung: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum ClimberEvent {
    Climbed,
    Rested,
}

#[derive(Block)]
pub(super) struct Climber;

impl Aggregate for Climber {
    type State = Rung;
    type Event = ClimberEvent;
    type Commands = (Climb, Rest);
    fn evolve(climber: Rung, event: &ClimberEvent, _: &Envelope<'_>) -> Rung {
        match event {
            ClimberEvent::Climbed => Rung { rung: climber.rung + 1 },
            ClimberEvent::Rested => climber,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct Climb {
    pub id: String,
}

impl Handles<Climb> for Climber {
    fn target(command: &Climb) -> String {
        command.id.clone()
    }
    fn decide(_: &Rung, _: &Climb, _: &Cx<'_>) -> Result<Vec<ClimberEvent>, Infallible> {
        Ok(vec![ClimberEvent::Climbed])
    }
    fn reply(_: &Rung, _: &Climb) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct Rest {
    pub id: String,
}

impl Handles<Rest> for Climber {
    fn target(command: &Rest) -> String {
        command.id.clone()
    }
    fn decide(_: &Rung, _: &Rest, _: &Cx<'_>) -> Result<Vec<ClimberEvent>, Infallible> {
        Ok(vec![ClimberEvent::Rested])
    }
    fn reply(_: &Rung, _: &Rest) {}
}

/// The rung the ladder ends at.
const TOP: i64 = 5;

/// A ladder nobody is meant to reach the top of. One climb is one rung, so
/// the rule breaks only after five climbs: more commands than a search of
/// every sequence goes through.
#[story]
fn ladder() -> Verify {
    let model = Model::builder("Ladder")
        .aggregate(Climber)
        .invariant(
            "NobodyReachesTheTop",
            rule!(|ladder| (ladder.instances(Climber)).all(|(_, climber)| climber.rung < TOP)),
        )
        .build()
        .expect("the ladder is well defined");
    Verify::new(&InMemory::new(model)).commands([act(Climb { id: "c-1" }), act(Rest { id: "c-1" })])
}

fn top() -> RuleId {
    RuleId::new("Ladder", "NobodyReachesTheTop")
}

/// The commands of the story that breaks the ladder's rule, by name.
fn climbs(report: &Report) -> Vec<&str> {
    let rule = report.rule(&top()).expect("the ladder's rule is in the report");
    (rule.breach().map(|breach| breach.sequence().steps()).into_iter().flatten())
        .filter_map(ScriptStep::command)
        .filter_map(|command| command.split([' ', '(']).next())
        .collect()
}

fn outcome(verify: Verify) -> Report {
    verify.run().unwrap_or_else(alchemy_domain_test::verify::NotVerified::into_report)
}

/// Mirrors "a rule that takes five commands to break is found by a walk,
/// and not by two commands".
#[test]
fn a_rule_five_commands_break_is_found_by_a_walk_and_not_by_two_commands() {
    let short = ladder().walks(0, 0).run().expect("two commands never reach the top");
    assert_eq!(short.rules()[0].standing(), Standing::Checked);
    assert_eq!(short.rules()[0].seen(), 10);
    let walked = outcome(ladder().walks(40, 12));
    // Five climbs by one climber: the shortest walk found that breaks it.
    assert_eq!(climbs(&walked), ["Climb"; 5]);
    assert_eq!(walked.rules()[0].standing(), Standing::Broken);
    assert_eq!(walked.sequences(), 46);
}

/// Mirrors "the same seed walks the same way". One walk of eight commands
/// reaches the top from seed 0, and not from seed 1.
#[test]
fn the_same_seed_walks_the_same_way() {
    let walk = |seed| outcome(ladder().walks(1, 8).seed(seed));
    let (first, again, other) = (walk(0), walk(0), walk(1));
    assert_eq!(climbs(&again), climbs(&first));
    assert_eq!(climbs(&first), ["Rest", "Climb", "Climb", "Climb", "Climb", "Climb"]);
    assert_eq!(other.rules()[0].standing(), Standing::Checked);
}

/// Mirrors "verifying a model walks it unless told not to". Every walk runs
/// on the real model: there is no reading of it to agree with.
#[test]
#[story]
fn verifying_a_model_walks_it_unless_told_not_to() {
    let not = ladder().run().expect_err("a walk reaches the top");
    assert_snapshot!("verifying_a_model_walks_it_unless_told_not_to", not.message());
    // The six sequences of up to two commands, then the 200 walks.
    assert_eq!(not.report().sequences(), 206);
    let passed = ladder().walks(0, 0).run().expect("two commands never reach the top");
    assert_eq!(passed.rules()[0].standing(), Standing::Checked);
    let ran = outcome(ladder().walks(10, 12));
    assert_eq!(ran.sequences(), 16);
}

/// Starts everything: each policy reacts to `Went`.
#[derive(Debug, Block)]
pub(super) struct Start;

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum StartEvent {
    Went,
}

impl Aggregate for Start {
    type State = ();
    type Event = StartEvent;
    type Commands = Go;
    fn evolve((): (), _: &StartEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct Go;

impl Handles<Go> for Start {
    fn target(_: &Go) -> String {
        "s".into()
    }
    fn decide((): &(), _: &Go, _: &Cx<'_>) -> Result<Vec<StartEvent>, Infallible> {
        Ok(vec![StartEvent::Went])
    }
    fn reply((): &(), _: &Go) {}
}

/// A door: once it is closed, a knock is refused.
#[derive(Debug, Block)]
pub(super) struct Door;

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum DoorEvent {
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
pub(super) struct Close;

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
pub(super) struct Knock;

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct Shut;

impl Handles<Knock> for Door {
    fn target(_: &Knock) -> String {
        "d".into()
    }
    fn decide(closed: &bool, _: &Knock, _: &Cx<'_>) -> Result<Vec<DoorEvent>, Shut> {
        if *closed { Err(Shut) } else { Ok(vec![DoorEvent::Knocked]) }
    }
    fn reply(_: &bool, _: &Knock) {}
}

#[derive(Debug, Default, Policy)]
#[policy(sources(Start))]
pub(super) struct KnockDoor;

impl Reacts<Start> for KnockDoor {
    async fn react(&self, cx: Effects, _: Trigger<Start>) {
        let _ = cx.send(Knock).await;
    }
}

#[derive(Debug, Default, Policy)]
#[policy(sources(Start))]
pub(super) struct CloseDoor;

impl Reacts<Start> for CloseDoor {
    async fn react(&self, cx: Effects, _: Trigger<Start>) {
        let _ = cx.send(Close).await;
    }
}

/// Two policies react to one `Went`: the knock lands only if it runs before the close.
fn doors() -> Verify {
    let model = Model::builder("Doors")
        .aggregate(Start)
        .aggregate(Door)
        .policy(|_| KnockDoor)
        .policy(|_| CloseDoor)
        .invariant(
            "EveryClosedDoorWasKnockedOn",
            rule!(|doors| {
                let knocked = (doors.events(Door)).any(|(_, event)| *event == DoorEvent::Knocked);
                (doors.instances(Door)).all(|(_, closed)| !closed || knocked)
            }),
        )
        .build()
        .expect("the doors are well defined");
    Verify::new(&InMemory::new(model)).commands([act(Go)])
}

#[test]
fn a_rule_one_order_of_two_reactions_breaks_is_found_by_walks_and_not_by_the_search() {
    let searched = doors().walks(0, 0).run().expect("the search runs what is ready in order");
    assert_eq!(searched.rules()[0].standing(), Standing::Checked);
    let walked = outcome(doors().walks(40, 2).seed(0));
    assert_eq!(walked.rules()[0].standing(), Standing::Broken);
}
