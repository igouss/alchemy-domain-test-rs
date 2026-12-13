//! `Verify` and the deaths a prover finds: shown, or failing the verification.

use super::counting::{Add, Count};
use super::prover::{dying, stub, verify};
use crate::prove::{Counterexample, Death, Verdict};
use crate::snapshot::assert_snapshot;
use crate::story::ScriptStep;
use crate::verify::*;
use crate::{InMemory, Model, Verify, act};
use alchemy_domain_derive::story;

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
    assert_eq!(report.rules()[0].standing(), Standing::Proved);
    let shown = report.to_string();
    assert_eq!(
        shown,
        "  ✓ Count.NonNegative (invariant): proved, looked at 7 times\n  ! Count.Add dies: attempt to add with overflow, on Add(1) from Counter { value: 9223372036854775807 }, a state the rules allow\n      Story::new()\n          .clock(\"2026-01-01T00:00:00.000Z\")\n          // from Counter { value: 9223372036854775807 }, a state the rules allow\n          .when(Add(1))  // dies: attempt to add with overflow\n  8 sequences run, with each event delivered twice, each reaction also run behind the others that wait"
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
    assert_snapshot!(
        "a_command_that_dies_fails_the_verification_when_deaths_fail_it",
        not.message()
    );
    // A proof with no death passes either way.
    verify()
        .proved_by(stub(Verdict::Proved))
        .deaths(Deaths::Fail)
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
}

#[test]
#[story]
fn a_death_a_sequence_reaches_fails_the_verification_whatever_deaths_says() {
    let in_memory = InMemory::new(Model::builder("Counting").aggregate(Count).build().unwrap());
    let verify = || Verify::new(&in_memory).commands([act(Add(1)), act(Add(i64::MAX))]).walks(0, 0);
    let not = verify().run().expect_err("the second command overflows");
    let stopped = |not: &NotVerified| {
        let rule = not.report().stopped().expect("the death stops the search");
        (rule.kind(), rule.breach().map(Breach::sequence).cloned())
    };
    for deaths in [Deaths::Shown, Deaths::Fail] {
        let failed = verify().deaths(deaths).run().expect_err("the second command overflows");
        assert_eq!(failed.message(), not.message());
        assert_eq!(stopped(&failed), stopped(&not), "{failed}");
    }
}
