//! `Verify` and the deaths a prover finds, or a sequence reaches: shown, or
//! failing the verification, each with the shortest story to it.

use super::prover::{Add, Count, dying, stub, verify};
use crate::prelude::*;
use crate::prove::{Counterexample, Death, Verdict};
use crate::snapshot::assert_snapshot;
use crate::story::ScriptStep;
use crate::verify::*;
use alchemy_domain_derive::story;
use std::convert::Infallible;

/// A death as a prover reports one: `Add` overflows from a large count.
#[story]
fn overflow() -> Death {
    Death {
        counterexample: Counterexample {
            state: "Counter { value: 9223372036854775807 }",
            command: "Add(1)",
            context: Vec::new(),
            now: "2026-01-01T00:00:00.000Z",
            command_id: "\"proof\"",
            version: "0",
            events: String::new(),
            after: String::new(),
            steps: vec![
                ScriptStep::Clock("2026-01-01T00:00:00.000Z"),
                ScriptStep::FromState("Counter { value: 9223372036854775807 }"),
                ScriptStep::Died {
                    command: Some("Add(1)"),
                    defect: "attempt to add with overflow",
                },
            ],
        },
        defect: "attempt to add with overflow",
    }
}

#[test]
#[story]
fn a_command_that_dies_is_shown_and_does_not_fail_the_verification_by_default() {
    let report = verify().proved_by(dying(overflow())).run().unwrap_or_else(|not| panic!("{not}"));
    // As upstream's Verify: the rule stands as proved, and the death is shown with its story.
    assert_eq!(report.rules[0].standing, Standing::Proved);
    let shown = report.to_string();
    assert_eq!(
        shown,
        "  ✓ Count.NonNegative (invariant): proved, looked at 7 times\n  ! Count.Add dies: attempt to add with overflow, on Add(1) from Counter { value: 9223372036854775807 }, a state the rules allow\n      Story::new()\n          .clock(\"2026-01-01T00:00:00.000Z\")\n          // from Counter { value: 9223372036854775807 }, a state the rules allow\n          .when(Add(1))  // dies: attempt to add with overflow\n  8 sequences run"
    );
}

#[test]
#[story]
fn a_command_that_dies_fails_the_verification_when_deaths_fail_it() {
    let not = verify()
        .proved_by(dying(overflow()))
        .deaths(Deaths::Fail)
        .run()
        .expect_err("a death fails it");
    assert_snapshot!("a_command_that_dies_fails_the_verification_when_deaths_fail_it", not.message);
    // A proof with no death passes either way.
    verify()
        .proved_by(stub(Verdict::Proved))
        .deaths(Deaths::Fail)
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
}

#[test]
#[story]
fn a_death_a_sequence_reaches_fails_the_verification_with_the_shortest_story_to_it() {
    let in_memory = InMemory::new(Model::builder("Counting").aggregate(Count).build().unwrap());
    // Whatever deaths a prover finds do: this one is the real code's, on a sequence run.
    for deaths in [Deaths::Shown, Deaths::Fail] {
        let not = Verify::new(&in_memory)
            .commands([act(Add(1)), act(Add(i64::MAX))])
            .deaths(deaths)
            .walks(0, 0)
            .run()
            .expect_err("the second command overflows");
        assert_snapshot!(
            "a_death_a_sequence_reaches_fails_the_verification_with_the_shortest_story_to_it",
            not.message
        );
        // Every sequence of one command lives: the first of two that dies is the story.
        let stopped = not.report.stopped.as_ref().expect("the death stops the search");
        assert_eq!(stopped.property, ModelProperty::NeverDies, "{not}");
        assert_eq!(
            stopped.story,
            [
                ScriptStep::When("Add(1)"),
                ScriptStep::Then { aggregate: "Count", target: "c", events: vec!["1"] },
                ScriptStep::Died {
                    command: Some("Add(9223372036854775807)"),
                    defect: "attempt to add with overflow",
                },
            ],
            "{not}"
        );
    }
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
    assert_snapshot!("a_death_after_a_command_is_sent_ends_the_story_after_it", not.message);
    let stopped = not.report.stopped.as_ref().expect("the death stops the search");
    assert_eq!(
        stopped.story,
        [
            ScriptStep::When("Add(1)"),
            ScriptStep::Then { aggregate: "Count", target: "c", events: vec!["1"] },
            ScriptStep::Died { command: None, defect: "the rule panics\nin two lines" },
        ],
        "{not}"
    );
    assert_eq!(not.report.sequences, 1);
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
    assert_snapshot!("a_saga_that_dies_stops_the_search_with_its_own_story", not.message);
    let stopped = not.report.stopped.as_ref().expect("the death stops the search");
    assert_eq!(stopped.property, ModelProperty::NoSagaDies, "{not}");
    let added = ScriptStep::Then { aggregate: "Count", target: "c", events: vec!["1"] };
    assert_eq!(stopped.story, [ScriptStep::When("Add(1)"), added], "{not}");
    assert_eq!(not.report.sequences, 1);
}
