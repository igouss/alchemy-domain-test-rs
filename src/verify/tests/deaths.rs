//! `Verify` and the deaths a sequence reaches: each fails the verification, with the shortest
//! story to it.

use super::counting::{Add, Count};
use crate::saga::{Executes, Operation, Saga};
use crate::snapshot::assert_snapshot;
use crate::story::ScriptStep;
use crate::verify::*;
use crate::{Effects, InMemory, Model, Policy, Reacts, Trigger, Verify, act, rule};
use alchemy_domain_derive::story;
use std::convert::Infallible;

#[test]
#[story]
fn a_death_a_sequence_reaches_fails_the_verification_with_the_shortest_story_to_it() {
    let in_memory = InMemory::new(Model::builder("Counting").aggregate(Count).build().unwrap());
    let not = Verify::new(&in_memory)
        .commands([act(Add(1)), act(Add(i64::MAX))])
        .walks(0, 0)
        .run()
        .expect_err("the second command overflows");
    assert_snapshot!(
        "a_death_a_sequence_reaches_fails_the_verification_with_the_shortest_story_to_it",
        not.message()
    );
    // Every sequence of one command lives: the first of two that dies is the story.
    let stopped = not.report().stopped().expect("the death stops the search");
    assert_eq!(stopped.kind(), RuleKind::NeverDies, "{not}");
    let breach = stopped.breach().expect("a stop is a breach");
    assert_eq!(
        breach.sequence(),
        &Sequence::Model {
            steps: vec![
                ScriptStep::When("Add(1)"),
                ScriptStep::Then { aggregate: "Count", target: "c", events: vec!["1"] },
                ScriptStep::Died {
                    command: Some("Add(9223372036854775807)"),
                    defect: "attempt to add with overflow",
                },
            ],
            out_of_order: false,
        },
        "{not}"
    );
    assert_eq!((breach.commands(), breach.found()), (2, Found::Searched), "{not}");
}

#[test]
#[story]
fn a_death_after_a_command_is_sent_ends_the_story_after_it() {
    // The model's own rule panics, after `Add(1)` commits.
    let in_memory = InMemory::new(
        Model::builder("Counting")
            .aggregate(Count)
            .invariant("Panics", rule!(|_| panic!("the rule panics\nin two lines")))
            .build()
            .unwrap(),
    );
    let not = Verify::new(&in_memory)
        .commands([act(Add(1))])
        .walks(0, 0)
        .run()
        .expect_err("the rule panics");
    assert_snapshot!("a_death_after_a_command_is_sent_ends_the_story_after_it", not.message());
    let stopped = not.report().stopped().expect("the death stops the search");
    assert_eq!(
        stopped.breach().map(Breach::sequence),
        Some(&Sequence::Model {
            steps: vec![
                ScriptStep::When("Add(1)"),
                ScriptStep::Then { aggregate: "Count", target: "c", events: vec!["1"] },
                ScriptStep::Died { command: None, defect: "the rule panics\nin two lines" },
            ],
            out_of_order: false,
        }),
        "{not}"
    );
    assert_eq!(not.report().sequences(), 1);
}

/// A bell nothing answers: no stub, no adapter.
#[derive(Clone, Debug, PartialEq, alchemy_domain_derive::Message)]
struct Ring;
impl Operation for Ring {
    const SYSTEM: &'static str = "Bell";
    const NAME: &'static str = "ring";
    type Output = ();
    type Error = Infallible;
}

/// Rings the bell, and is done.
#[derive(Saga)]
struct Ringing;
impl Executes<Ringing> for Ringing {
    async fn run(&self, cx: Effects, _: String, (): ()) -> Result<(), Infallible> {
        let _ = cx.call(Ring).await;
        Ok(())
    }
}

/// Starts a ringing run for each count.
#[derive(Policy)]
#[policy(sources(Count))]
struct RingOnCount;
impl Reacts<Count> for RingOnCount {
    async fn react(&self, cx: Effects, trigger: Trigger<Count>) {
        cx.start(Ringing, trigger.source.id(), ()).await;
    }
}

#[test]
#[story]
fn a_saga_that_dies_stops_the_search_with_its_own_story() {
    let in_memory = InMemory::new(
        Model::builder("Bells")
            .aggregate(Count)
            .policy(|_| RingOnCount)
            .saga(Ringing, |_| Ringing)
            .build()
            .unwrap(),
    );
    let not = Verify::new(&in_memory)
        .commands([act(Add(1))])
        .walks(0, 0)
        .run()
        .expect_err("the run rings a bell nothing answers");
    assert_snapshot!("a_saga_that_dies_stops_the_search_with_its_own_story", not.message());
    let stopped = not.report().stopped().expect("the death stops the search");
    assert_eq!(stopped.kind(), RuleKind::NoSagaDies, "{not}");
    let added = ScriptStep::Then { aggregate: "Count", target: "c", events: vec!["1"] };
    let sequence = stopped.breach().map(Breach::sequence);
    assert_eq!(
        sequence,
        Some(&Sequence::Model {
            steps: vec![ScriptStep::When("Add(1)"), added],
            out_of_order: false,
        }),
        "{not}"
    );
    assert_eq!(not.report().sequences(), 1);
}
