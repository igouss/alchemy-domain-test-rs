//! A story holds a rule of the model as `Verify` holds it (`holds_rule`): an aggregate's at each
//! commit, the model's whenever nothing is left to react, an `eventually` at rest. The tanks here
//! have a rule of each kind, and nothing in them keeps any.

use crate::printed::failed_at;
use alchemy_domain_test::aggregate::Transition;
use alchemy_domain_test::decision::{Decision, DecisionTransition, Slot};
use alchemy_domain_test::effects::Due;
use alchemy_domain_test::saga::Operation;
use alchemy_domain_test::story::{StepKind, StoryFailure, WhiteBox};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Handles, InMemory, Invariant, Message, Model,
    Policy, Reacts, Story, Trigger, rule, story,
};
use std::convert::Infallible;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum TankEvent {
    Filled { by: i64 },
    Drained { by: i64 },
}

/// A tank's level: nothing stops it going below zero.
#[derive(Debug, Block)]
pub(crate) struct Tank;

impl Aggregate for Tank {
    type State = i64;
    type Event = TankEvent;
    type Commands = (Fill, Drain);
    fn evolve(level: i64, event: &TankEvent, _: &Envelope<'_>) -> i64 {
        match event {
            TankEvent::Filled { by } => level + by,
            TankEvent::Drained { by } => level - by,
        }
    }
    fn invariants() -> Vec<Invariant<i64>> {
        vec![Invariant::new("NeverBelowZero", rule!(|level| *level >= 0))]
    }
    fn transitions() -> Vec<Transition<Self>> {
        vec![Transition::new("FillsAtMostTen", rule!(|step| step.after() - step.before() <= 10))]
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct Fill {
    pub id: String,
    pub by: i64,
}

impl Handles<Fill> for Tank {
    fn target(fill: &Fill) -> String {
        fill.id.clone()
    }
    fn decide(_: &i64, fill: &Fill, _: &Cx<'_>) -> Result<Vec<TankEvent>, Infallible> {
        Ok(vec![TankEvent::Filled { by: fill.by }])
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct Drain {
    pub id: String,
    pub by: i64,
}

impl Handles<Drain> for Tank {
    fn target(drain: &Drain) -> String {
        drain.id.clone()
    }
    fn decide(_: &i64, drain: &Drain, _: &Cx<'_>) -> Result<Vec<TankEvent>, Infallible> {
        Ok(vec![TankEvent::Drained { by: drain.by }])
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct Pour {
    pub from: String,
    pub to: String,
    pub by: i64,
}

/// Pours from one tank into another: what is over ten spills.
pub(crate) struct Pouring;

impl Decision for Pouring {
    type Command = Pour;
    type Reads = (Slot<Tank>, Slot<Tank>);
    fn reads(pour: &Pour) -> (String, String) {
        (pour.from.clone(), pour.to.clone())
    }
    fn decide((from, to): &mut Self::Reads, pour: &Pour, _: &Cx<'_>) -> Result<(), Infallible> {
        from.record(TankEvent::Drained { by: pour.by });
        to.record(TankEvent::Filled { by: pour.by.min(10) });
        Ok(())
    }
    fn transitions() -> Vec<DecisionTransition<Self>> {
        vec![DecisionTransition::new(
            "PouringKeepsWater",
            rule!(|step| {
                let total = |(from, to): &Self::Reads| from.state() + to.state();
                total(step.after()) == total(step.before())
            }),
        )]
    }
}

/// An hour after a tank is filled, it is drained by as much.
#[derive(Debug, Policy)]
#[policy(sources(Tank))]
pub(crate) struct Empty;

impl Reacts<Tank> for Empty {
    async fn react(&self, cx: Effects, trigger: Trigger<Tank>) {
        if let TankEvent::Filled { by } = trigger.event {
            let drain = Drain { id: trigger.source.id().into(), by };
            cx.schedule(drain, Due::after(Duration::from_hours(1))).await;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct Read {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct Level {
    pub level: i64,
}

impl Operation for Read {
    const SYSTEM: &'static str = "Meter";
    const NAME: &'static str = "read";
    type Output = Level;
    type Error = Infallible;
}

/// A tank filled by seven is read off its meter.
#[derive(Debug, Policy)]
#[policy(sources(Tank))]
pub(crate) struct Gauge;

impl Reacts<Tank> for Gauge {
    fn reacts_to(event: &TankEvent) -> bool {
        matches!(event, TankEvent::Filled { by: 7 })
    }

    async fn react(&self, cx: Effects, trigger: Trigger<Tank>) {
        let Ok(_) = cx.call(Read { id: trigger.source.id().into() }).await;
    }
}

fn tanks() -> InMemory {
    InMemory::new(
        Model::builder("Tanks")
            .aggregate(Tank)
            .decision(Pouring)
            .policy(|_| Empty)
            .policy(|_| Gauge)
            .invariant(
                "AtMostFifteenInAll",
                rule!(|tanks| (tanks.instances(Tank)).map(|(_, level)| *level).sum::<i64>() <= 15),
            )
            .relation(
                "NoTwoTanksAtOneLevel",
                (Tank, Tank),
                rule!(|(first, second)| *first.state == 0 || first.state != second.state),
            )
            .eventually(
                "EveryTankEndsEmpty",
                rule!(|tanks| (tanks.instances(Tank)).all(|(_, level)| *level == 0)),
            )
            .sometimes(
                "SomeTankHoldsTen",
                rule!(|tanks| (tanks.instances(Tank)).any(|(_, level)| *level == 10)),
            )
            .build()
            .expect("the tanks are well defined"),
    )
}

fn fails(story: &Story<WhiteBox, impl Sized, impl Sized>) -> StoryFailure {
    story.outcome_on(&tanks()).expect_err("the rule is broken")
}

#[test]
#[story]
fn an_aggregates_invariant_is_held_at_each_commit() {
    let failure = fails(
        &Story::new()
            .when(Drain { id: "t-1", by: 5 })
            .then(&Tank::at("t-1"), [TankEvent::Drained { by: 5 }])
            .holds_rule("Tank", "NeverBelowZero"),
    );
    assert_eq!(failed_at(&failure), (3, StepKind::Holds, "Tank.NeverBelowZero"));
    assert_eq!(
        failure.reason(),
        "Holds: Tank.NeverBelowZero (invariant) is broken after step 1: Tank/t-1 is -5"
    );
}

#[test]
#[story]
fn an_aggregates_transition_is_held_at_each_commit() {
    let failure = fails(
        &Story::new()
            .when(Fill { id: "t-1", by: 12 })
            .then(&Tank::at("t-1"), [TankEvent::Filled { by: 12 }])
            .holds_rule("Tank", "FillsAtMostTen"),
    );
    assert_eq!(failed_at(&failure), (3, StepKind::Holds, "Tank.FillsAtMostTen"));
    assert_eq!(
        failure.reason(),
        "Holds: Tank.FillsAtMostTen (transition) is broken after step 1: Fill { id: \"t-1\", by: 12 } went from Tank/t-1 0 to Tank/t-1 12"
    );
}

#[test]
#[story]
fn a_decisions_transition_is_held_at_each_commit() {
    let failure = fails(
        &Story::new()
            .when(Pour { from: "t-1", to: "t-2", by: 12 })
            .then(&Tank::at("t-1"), [TankEvent::Drained { by: 12 }])
            .then(&Tank::at("t-2"), [TankEvent::Filled { by: 10 }])
            .holds_rule("Pour", "PouringKeepsWater"),
    );
    assert_eq!(failed_at(&failure), (4, StepKind::Holds, "Pour.PouringKeepsWater"));
    assert_eq!(
        failure.reason(),
        "Holds: Pour.PouringKeepsWater (transition) is broken after step 1: Pour { from: \"t-1\", to: \"t-2\", by: 12 } went from Tank/t-1 0, Tank/t-2 0 to Tank/t-1 -12, Tank/t-2 10"
    );
}

#[test]
#[story]
fn a_model_invariant_is_held_whenever_nothing_is_left_to_react() {
    let failure = fails(
        &Story::new()
            .when(Fill { id: "t-1", by: 10 })
            .then(&Tank::at("t-1"), [TankEvent::Filled { by: 10 }])
            .when(Fill { id: "t-2", by: 6 })
            .then(&Tank::at("t-2"), [TankEvent::Filled { by: 6 }])
            .holds_rule("Tanks", "AtMostFifteenInAll"),
    );
    assert_eq!(failed_at(&failure), (5, StepKind::Holds, "Tanks.AtMostFifteenInAll"));
    assert_eq!(
        failure.reason(),
        "Holds: Tanks.AtMostFifteenInAll (model invariant) is broken after step 3: it does not hold with nothing left to react"
    );
}

#[test]
#[story]
fn a_relation_is_held_whenever_nothing_is_left_to_react() {
    let failure = fails(
        &Story::new()
            .when(Fill { id: "t-1", by: 3 })
            .then(&Tank::at("t-1"), [TankEvent::Filled { by: 3 }])
            .when(Fill { id: "t-2", by: 3 })
            .then(&Tank::at("t-2"), [TankEvent::Filled { by: 3 }])
            .holds_rule("Tanks", "NoTwoTanksAtOneLevel"),
    );
    assert_eq!(failed_at(&failure), (5, StepKind::Holds, "Tanks.NoTwoTanksAtOneLevel"));
    assert_eq!(
        failure.reason(),
        "Holds: Tanks.NoTwoTanksAtOneLevel (relation) is broken after step 3: it does not hold with nothing left to react"
    );
}

#[test]
#[story]
fn an_eventually_is_held_once_everything_has_run() {
    let failure = fails(
        &Story::new()
            .when(Fill { id: "t-1", by: 5 })
            .then(&Tank::at("t-1"), [TankEvent::Filled { by: 5 }])
            .when(Drain { id: "t-1", by: 5 })
            .then(&Tank::at("t-1"), [TankEvent::Drained { by: 5 }])
            .clock("2026-01-01T01:00:00.000Z")
            .then(&Tank::at("t-1"), [TankEvent::Drained { by: 5 }])
            .holds_rule("Tanks", "EveryTankEndsEmpty"),
    );
    assert_eq!(failed_at(&failure), (7, StepKind::Holds, "Tanks.EveryTankEndsEmpty"));
    assert_eq!(
        failure.reason(),
        "Holds: Tanks.EveryTankEndsEmpty (eventually) is broken: it does not hold once everything has run"
    );
}

/// The rule held all along: one broken on the way fails the story, though the end state keeps it.
#[test]
#[story]
fn a_rule_broken_on_the_way_fails_though_the_end_keeps_it() {
    let failure = fails(
        &Story::new()
            .when(Fill { id: "t-1", by: 12 })
            .then(&Tank::at("t-1"), [TankEvent::Filled { by: 12 }])
            .when(Drain { id: "t-1", by: 12 })
            .then(&Tank::at("t-1"), [TankEvent::Drained { by: 12 }])
            .holds_rule("Tank", "FillsAtMostTen"),
    );
    assert_eq!(failed_at(&failure), (5, StepKind::Holds, "Tank.FillsAtMostTen"));
    assert_eq!(
        failure.reason(),
        "Holds: Tank.FillsAtMostTen (transition) is broken after step 1: Fill { id: \"t-1\", by: 12 } went from Tank/t-1 0 to Tank/t-1 12"
    );
}

#[test]
#[story]
fn an_eventually_with_work_still_scheduled_fails_and_says_so() {
    let failure = fails(
        &Story::new()
            .when(Fill { id: "t-1", by: 5 })
            .then(&Tank::at("t-1"), [TankEvent::Filled { by: 5 }])
            .holds_rule("Tanks", "EveryTankEndsEmpty"),
    );
    assert_eq!(failed_at(&failure), (3, StepKind::Holds, "Tanks.EveryTankEndsEmpty"));
    assert_eq!(
        failure.reason(),
        "Holds: Tanks.EveryTankEndsEmpty (eventually) is held once everything has run, and work is still scheduled at 2026-01-01T01:00:00.000Z"
    );
}

#[test]
#[story]
fn an_eventually_with_a_call_waiting_fails_and_says_so() {
    let failure = Story::new()
        .when(Fill { id: "t-1", by: 7 })
        .call(Read { id: "t-1" })
        .holds_rule("Tanks", "EveryTankEndsEmpty")
        .succeed::<Read>(Level { level: 7 })
        .outcome_on(&tanks().stub::<Read>())
        .expect_err("the meter has not answered");
    assert_eq!(failed_at(&failure), (3, StepKind::Holds, "Tanks.EveryTankEndsEmpty"));
    assert_eq!(
        failure.reason(),
        "Holds: Tanks.EveryTankEndsEmpty (eventually) is held once everything has run, and a call waits for its answer"
    );
}

#[test]
#[story]
fn a_given_history_that_breaks_a_held_invariant_fails_the_step() {
    let failure = fails(
        &Story::new()
            .given(&Tank::at("t-1"), [TankEvent::Drained { by: 5 }])
            .holds_rule("Tank", "NeverBelowZero"),
    );
    assert_eq!(failed_at(&failure), (2, StepKind::Holds, "Tank.NeverBelowZero"));
    let broken = "Holds: Tank.NeverBelowZero (invariant) is broken after step 1: Tank/t-1 is -5";
    assert_eq!(failure.reason(), broken);
}

#[test]
#[story]
fn a_sometimes_is_reached_not_held() {
    let failure = fails(&Story::new().holds_rule("Tanks", "SomeTankHoldsTen"));
    assert_eq!(failed_at(&failure), (1, StepKind::Holds, "Tanks.SomeTankHoldsTen"));
    assert_eq!(failure.reason(), "Holds: Tanks.SomeTankHoldsTen (sometimes) is reached, not held");
}

#[test]
#[story]
fn a_rule_the_model_does_not_have_fails_the_step() {
    let failure = fails(&Story::new().holds_rule("Tank", "NeverOverflows"));
    assert_eq!(failed_at(&failure), (1, StepKind::Holds, "Tank.NeverOverflows"));
    assert_eq!(failure.reason(), "Holds: Tank.NeverOverflows: the model has no rule of that name");
}

/// A story that enforces invariants still holds a transition, which nothing enforces.
#[test]
#[story]
fn a_story_that_enforces_invariants_holds_a_transition() {
    let failure = Story::new()
        .when(Fill { id: "t-1", by: 12 })
        .then(&Tank::at("t-1"), [TankEvent::Filled { by: 12 }])
        .holds_rule("Tank", "FillsAtMostTen")
        .outcome_on(&tanks().enforce_invariants())
        .expect_err("the fill is over ten");
    assert_eq!(failed_at(&failure), (3, StepKind::Holds, "Tank.FillsAtMostTen"));
}

#[test]
#[story]
fn a_story_whose_rules_hold_passes() {
    Story::new()
        .when(Fill { id: "t-1", by: 5 })
        .then(&Tank::at("t-1"), [TankEvent::Filled { by: 5 }])
        .holds_rule("Tank", "NeverBelowZero")
        .holds_rule("Tank", "FillsAtMostTen")
        .holds_rule("Tanks", "AtMostFifteenInAll")
        .clock("2026-01-01T01:00:00.000Z")
        .then(&Tank::at("t-1"), [TankEvent::Drained { by: 5 }])
        .holds_rule("Tanks", "EveryTankEndsEmpty")
        .check_on(&tanks());
}
