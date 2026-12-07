//! `Verify` and the deaths a prover finds, or a sequence reaches: shown, or
//! failing the verification, each with the shortest story to it.

use super::prover::{Add, Count, dying, stub, verify};
use crate::prelude::*;
use crate::story::ScriptStep;
use crate::verify::prover::{Counterexample, Death, Verdict};
use crate::verify::*;

/// A death as a prover reports one: `Add` overflows from a large count.
fn overflow() -> Death {
    Death {
        counterexample: Counterexample {
            state: "Counter { value: 9223372036854775807 }".into(),
            command: "Add(1)".into(),
            context: Vec::new(),
            now: "2026-01-01T00:00:00.000Z".into(),
            command_id: "\"proof\"".into(),
            version: "0".into(),
            events: String::new(),
            after: String::new(),
            steps: vec![
                ScriptStep::Clock(Timestamp::parse("2026-01-01T00:00:00.000Z").expect("a time")),
                ScriptStep::FromState("Counter { value: 9223372036854775807 }".into()),
                ScriptStep::Died {
                    command: Some("Add(1)".into()),
                    defect: "attempt to add with overflow".into(),
                },
            ],
        },
        defect: "attempt to add with overflow".into(),
    }
}

#[test]
fn a_command_that_dies_is_shown_and_does_not_fail_the_verification_by_default() {
    let report = verify()
        .prove(dying(overflow()))
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    // As upstream's Verify: the rule stands as proved, and the death is shown with its story.
    assert_eq!(report.rules[0].standing, Standing::Proved);
    let shown = report.to_string();
    assert_eq!(
        shown,
        "  ✓ Count.NonNegative (invariant): proved, looked at 7 times\n  ! Count.Add dies: attempt to add with overflow, on Add(1) from Counter { value: 9223372036854775807 }, a state the rules allow\n      story.scenario()\n          .clock(Timestamp::parse(\"2026-01-01T00:00:00.000Z\").unwrap())\n          // from Counter { value: 9223372036854775807 }, a state the rules allow\n          .when(Add(1))  // dies: attempt to add with overflow\n  8 sequences run"
    );
}

#[test]
fn a_command_that_dies_fails_the_verification_when_deaths_fail_it() {
    let not = verify()
        .prove(dying(overflow()))
        .deaths(Deaths::Fail)
        .run()
        .expect_err("a death fails it");
    assert_eq!(
        not.message,
        [
            "Count.Add dies from a state the rules allow: attempt to add with overflow",
            "",
            "  ✓ Count.NonNegative (invariant): proved, looked at 7 times",
            "  ! Count.Add dies: attempt to add with overflow, on Add(1) from Counter { value: 9223372036854775807 }, a state the rules allow",
            "      story.scenario()",
            "          .clock(Timestamp::parse(\"2026-01-01T00:00:00.000Z\").unwrap())",
            "          // from Counter { value: 9223372036854775807 }, a state the rules allow",
            "          .when(Add(1))  // dies: attempt to add with overflow",
            "  8 sequences run",
        ]
        .join("\n")
    );
    // A proof with no death passes either way.
    verify()
        .prove(stub(Verdict::Proved))
        .deaths(Deaths::Fail)
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
}

#[test]
fn a_death_a_sequence_reaches_fails_the_verification_with_the_shortest_story_to_it() {
    let story = Story::new(
        Model::builder("Counting")
            .aggregate::<Count>()
            .build()
            .unwrap(),
    );
    // Whatever deaths a prover finds do: this one is the real code's, on a sequence run.
    for deaths in [Deaths::Shown, Deaths::Fail] {
        let not = Verify::new(&story)
            .commands([act(Add(1)), act(Add(i64::MAX))])
            .deaths(deaths)
            .walks(0, 0)
            .run()
            .expect_err("the second command overflows");
        assert_eq!(
            not.message,
            [
                "the model's code never dies is broken: attempt to add with overflow",
                "  The sequence that breaks it, as a story:",
                "    story.scenario()",
                "        .when(Add(1))",
                "        .when(Add(9223372036854775807))  // dies: attempt to add with overflow",
                "",
                "  ✓ Count.NonNegative (invariant): checked, looked at 4 times",
                "  4 sequences run",
            ]
            .join("\n")
        );
        // Every sequence of one command lives: the first of two that dies is the story.
        let stopped = not
            .report
            .stopped
            .as_ref()
            .expect("the death stops the search");
        assert_eq!(stopped.property, ModelProperty::NeverDies, "{not}");
        assert_eq!(
            stopped.story,
            [
                ScriptStep::When("Add(1)".into()),
                ScriptStep::Died {
                    command: Some("Add(9223372036854775807)".into()),
                    defect: "attempt to add with overflow".into(),
                },
            ],
            "{not}"
        );
    }
}

#[test]
fn a_death_after_a_command_is_sent_ends_the_story_after_it() {
    // The model's own rule panics, after `Add(1)` commits.
    let story = Story::new(
        Model::builder("Counting")
            .aggregate::<Count>()
            .invariant("Panics", |_| panic!("the rule panics\nin two lines"))
            .build()
            .unwrap(),
    );
    let not = Verify::new(&story)
        .commands([act(Add(1))])
        .walks(0, 0)
        .run()
        .expect_err("the rule panics");
    assert_eq!(
        not.message,
        [
            "the model's code never dies is broken: the rule panics",
            "in two lines",
            "  The sequence that breaks it, as a story:",
            "    story.scenario()",
            "        .when(Add(1))",
            "        // dies: the rule panics",
            "        //   in two lines",
            "",
            "  ? Count.NonNegative (invariant): unseen, looked at 0 times",
            "  ✓ Counting.Panics (model invariant): checked, looked at 1 times",
            "  1 sequences run",
        ]
        .join("\n")
    );
    let stopped = not
        .report
        .stopped
        .as_ref()
        .expect("the death stops the search");
    assert_eq!(
        stopped.story,
        [
            ScriptStep::When("Add(1)".into()),
            ScriptStep::Died {
                command: None,
                defect: "the rule panics\nin two lines".into(),
            },
        ],
        "{not}"
    );
    assert_eq!(not.report.sequences, 1);
}
