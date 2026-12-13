//! Mirrors `test/Faults.test.ts`: the reactions that wait at the same time run in no set order, so
//! a model whose rule holds only in the order it lists its policies in breaks it.

use crate::printed::printed_stories;
use crate::snapshot::assert_snapshot;
use alchemy_domain_test::story::ScriptStep;
use alchemy_domain_test::verify::{Found, RuleId, Sequence, Standing};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Handles, InMemory, Message, Model, Policy,
    Reacts, Story, Trigger, Verify, act, rule, story,
};
use std::convert::Infallible;

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum RoundEvent {
    Opened,
}

/// A round, opened once (`test/fixtures/Tally.model.ts`).
#[derive(Debug, Block)]
pub(super) struct Round;

impl Aggregate for Round {
    type State = bool;
    type Event = RoundEvent;
    type Commands = OpenRound;
    fn evolve(_: bool, _: &RoundEvent, _: &Envelope<'_>) -> bool {
        true
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct AlreadyOpen;

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = AlreadyOpen)]
pub(super) struct OpenRound {
    pub id: String,
}

impl Handles<OpenRound> for Round {
    fn target(command: &OpenRound) -> String {
        command.id.clone()
    }
    fn decide(open: &bool, _: &OpenRound, _: &Cx<'_>) -> Result<Vec<RoundEvent>, AlreadyOpen> {
        if *open { Err(AlreadyOpen) } else { Ok(vec![RoundEvent::Opened]) }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum ScoreEvent {
    OneAdded,
    Doubled,
}

/// A round's score, kept under the round's id.
#[derive(Debug, Block)]
pub(super) struct Score;

impl Aggregate for Score {
    type State = i64;
    type Event = ScoreEvent;
    type Commands = (AddOne, Double);
    fn evolve(points: i64, event: &ScoreEvent, _: &Envelope<'_>) -> i64 {
        match event {
            ScoreEvent::OneAdded => points + 1,
            ScoreEvent::Doubled => points * 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct AddOne {
    pub id: String,
}

impl Handles<AddOne> for Score {
    fn target(command: &AddOne) -> String {
        command.id.clone()
    }
    fn decide(_: &i64, _: &AddOne, _: &Cx<'_>) -> Result<Vec<ScoreEvent>, Infallible> {
        Ok(vec![ScoreEvent::OneAdded])
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct Double {
    pub id: String,
}

impl Handles<Double> for Score {
    fn target(command: &Double) -> String {
        command.id.clone()
    }
    fn decide(_: &i64, _: &Double, _: &Cx<'_>) -> Result<Vec<ScoreEvent>, Infallible> {
        Ok(vec![ScoreEvent::Doubled])
    }
}

/// Whenever a round opens, give it a point.
#[derive(Debug, Policy)]
#[policy(sources(Round))]
pub(super) struct Award;

impl Reacts<Round> for Award {
    async fn react(&self, cx: Effects, trigger: Trigger<Round>) {
        let _ = cx.send(AddOne { id: trigger.source.id().into() }).await;
    }
}

/// Whenever a round opens, double its score.
#[derive(Debug, Policy)]
#[policy(sources(Round))]
pub(super) struct Bonus;

impl Reacts<Round> for Bonus {
    async fn react(&self, cx: Effects, trigger: Trigger<Round>) {
        let _ = cx.send(Double { id: trigger.source.id().into() }).await;
    }
}

/// Two policies react to the same event and write the same score. Award is listed first, so a
/// reader expects a point, then the bonus: two points. Nothing promises that order.
fn tally() -> InMemory {
    InMemory::new(
        Model::builder("Tally")
            .aggregate(Round)
            .aggregate(Score)
            .policy(|_| Award)
            .policy(|_| Bonus)
            .invariant(
                "AnOpenRoundScoresTwo",
                rule!(|tally| (tally.instances(Score)).all(|(_, points)| *points == 2)),
            )
            .build()
            .expect("the tally is well defined"),
    )
}

#[story]
fn verify(reorder: bool) -> Verify {
    let open = act(OpenRound { id: "r" });
    Verify::new(&tally()).commands([open]).depth(1).walks(0, 0).reorder(reorder)
}

/// Mirrors "two reactions to one event run in either order". In the order written the rule
/// holds; the search with `reorder` also runs the bonus first, and nothing doubled is nothing.
/// (walks.rs's doors pin that walks, picking orders at random, reach such a rule without it.)
#[test]
#[story]
fn two_reactions_to_one_event_run_in_either_order() {
    let written = verify(false).run().expect("in the order written, the round scores two");
    assert_eq!(written.rules()[0].standing(), Standing::Checked);
    assert_eq!(written.sequences(), 1);

    let any = verify(true).run().expect_err("the bonus first scores one");
    assert_snapshot!("two_reactions_to_one_event_run_in_either_order", any.message());
    let rule = any.report().rule(&RuleId::new("Tally", "AnOpenRoundScoresTwo")).expect("its rule");
    let breach = rule.breach().expect("the rule is broken");
    assert_eq!((breach.found(), breach.commands()), (Found::Searched, 1));
    assert_eq!(
        breach.sequence(),
        &Sequence::Model(vec![
            ScriptStep::When("OpenRound { id: \"r\" }"),
            ScriptStep::Then {
                aggregate: "Round",
                target: "r",
                events: vec!["RoundEvent::Opened"]
            },
            ScriptStep::Then {
                aggregate: "Score",
                target: "r",
                events: vec!["ScoreEvent::Doubled", "ScoreEvent::OneAdded"],
            },
        ])
    );
    // The story printed pastes, and says the order that broke the rule: in the order written
    // the score takes its point first, so its third step fails there.
    let pasted = Story::new()
        .when(OpenRound { id: "r" })
        .then(&Round::at("r"), [RoundEvent::Opened])
        .then(&Score::at("r"), [ScoreEvent::Doubled, ScoreEvent::OneAdded]);
    assert_eq!([pasted.to_string()], printed_stories(any.message()).as_slice());
    assert_eq!(pasted.outcome_on(&tally()).expect_err("the order written").step(), 3);
}
