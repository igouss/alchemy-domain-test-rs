//! Mirrors `test/Eventually.test.ts`: an invariant says what is never true
//! along the way; `eventually` says where every sequence ends up, once
//! nothing is left to react or come due.

use super::{chores, lingering, standings, start};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::{RuleId, RuleKind, Standing};

/// Mirrors "a rule that is false along the way holds in the end, past the
/// commands a caller sends": one command from a caller, and the two
/// schedules after it run to the end. (Upstream's `outcomes`, the story
/// that reaches each event, has no counterpart in the report.)
#[test]
fn a_rule_false_along_the_way_holds_in_the_end() {
    let report = Verify::new(&chores())
        .commands([start()])
        .depth(1)
        .walks(0, 0)
        .run()
        .expect("every chore ends dropped");
    assert_eq!(
        standings(&report),
        [(
            RuleId::new("Chores", "EveryChoreIsDropped"),
            RuleKind::Eventually,
            Standing::Checked
        )]
    );
    assert_eq!(report.rules[0].seen, 1);
    assert_eq!(report.sequences, 1);
}

/// Mirrors "a sequence that ends without it is found, and the check fails":
/// the chore is started and nudged, and nothing drops it.
#[test]
fn a_sequence_that_ends_without_it_is_found() {
    let not = Verify::new(&lingering())
        .commands([start()])
        .depth(1)
        .walks(0, 0)
        .run()
        .expect_err("a nudged chore stays started");
    // Upstream's story says the nudge was sent an hour later; here the clock
    // moves an hour, and the nudge scheduled for then runs.
    assert_eq!(
        not.message,
        [
            "Lingering.EveryChoreIsDropped (eventually) is broken: it does not hold once everything has run",
            "  The sequence that breaks it, as a story:",
            "    story.scenario()",
            "        .when(Start { id: \"c-1\" })",
            "        .clock(Timestamp::parse(\"2026-01-01T01:00:00.000Z\").unwrap())",
            "",
            "  ✗ Lingering.EveryChoreIsDropped (eventually): broken, looked at 1 times",
            "  1 sequences run",
        ]
        .join("\n")
    );
}
