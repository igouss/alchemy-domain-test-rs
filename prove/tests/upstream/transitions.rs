//! Mirrors `test/Transitions.test.ts`: a transition is proved for the
//! commands that keep it and broken by the one that does not, and the
//! search finds the shortest sequence that breaks it.

use super::{Counter, Operator, commands, count_and_clear, counters, rule};
use alchemy_domain_prove::Prove;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::prover::{ContextValue, Verdict};
use alchemy_domain_test::verify::{RuleId, Standing};

/// Mirrors "a transition is proved for the commands that keep it, and
/// broken by the one that does not".
#[test]
fn a_transition_is_proved_for_the_commands_that_keep_it_and_broken_by_the_one_that_does_not() {
    let proof = Prove::new(Counter).provided::<Operator>().run();
    // Every state Clear leaves is one the invariant allows: only the step is wrong.
    for command in ["Count", "Clear"] {
        assert!(proof.verdict("NotNegative", command).is_some_and(Verdict::is_proved), "{proof}");
    }
    assert!(proof.verdict("NeverGoesDown", "Count").is_some_and(Verdict::is_proved), "{proof}");
    let Some(Verdict::Violated(found)) = proof.verdict("NeverGoesDown", "Clear") else {
        panic!("{proof}")
    };
    // Upstream's solver starts from a count of 1; z3 here picks 37.
    assert_eq!(
        (found.state.as_str(), found.after.as_str()),
        ("CounterState { count: 37 }", "CounterState { count: 0 }")
    );
    for command in ["Count", "Clear"] {
        assert!(
            proof.verdict("CountsWhatItWasAsked", command).is_some_and(Verdict::is_proved),
            "{proof}"
        );
    }
    // The transition reads who sent the command, and Clear never asks.
    let Some(Verdict::Violated(sent)) = proof.verdict("OnlyAnAdminClears", "Clear") else {
        panic!("{proof}")
    };
    let operator = Some("Operator { admin: false }".to_string());
    assert_eq!(sent.context, [ContextValue { name: "Operator", value: operator }], "{proof}");
    // An `Int` is an `i64` whose arithmetic is checked: counting past the
    // largest dies, where upstream's integers have no largest.
    let count = proof.command("Count").expect("the proof decides Count");
    assert_eq!(
        count.dies.as_ref().map(|death| death.defect.as_str()),
        Some("Int addition overflowed")
    );
    assert!(!proof.proved());
}

/// Mirrors "the explorer finds the shortest sequence that breaks a transition".
#[test]
#[story]
fn the_search_finds_the_shortest_sequence_that_breaks_a_transition() {
    let not = Verify::new(&counters())
        .provide(Operator { admin: false })
        .commands(count_and_clear())
        .walks(0, 0)
        .prove(Prove::new(Counter).provided::<Operator>())
        .run()
        .expect_err("Clear takes the count down");
    for proved in ["NotNegative", "CountsWhatItWasAsked"] {
        let proved = rule(&not.report, &RuleId::new("Counter", proved));
        assert_eq!(proved.standing, Standing::Proved, "{not}");
    }
    // Clear does nothing on a new counter: the count has to go up first.
    let goes_down = rule(&not.report, &RuleId::new("Counter", "NeverGoesDown"));
    assert_eq!(goes_down.standing, Standing::Broken);
    assert_eq!(commands(goes_down), ["Count", "Clear"]);
    assert_eq!(
        not.message,
        [
            "Counter.NeverGoesDown (transition) is broken: Clear { id: \"c-1\" } went from Counter/c-1 CounterState { count: 1 } to Counter/c-1 CounterState { count: 0 }",
            "  The sequence that breaks it, as a story:",
            "    Story::new()",
            "        .provide(Operator { admin: false })",
            "        .when(Count { id: \"c-1\", by: 1 })",
            "        .when(Clear { id: \"c-1\" })",
            "Counter.OnlyAnAdminClears (transition) is broken: Clear { id: \"c-1\" } went from Counter/c-1 CounterState { count: 1 } to Counter/c-1 CounterState { count: 0 }",
            "  The sequence that breaks it, as a story:",
            "    Story::new()",
            "        .provide(Operator { admin: false })",
            "        .when(Count { id: \"c-1\", by: 1 })",
            "        .when(Clear { id: \"c-1\" })",
            "",
            "  ✓ Counter.NotNegative (invariant): proved, looked at 21 times",
            "  ✗ Counter.NeverGoesDown (transition): broken, looked at 8 times",
            "  ✓ Counter.CountsWhatItWasAsked (transition): proved, looked at 8 times",
            "  ✗ Counter.OnlyAnAdminClears (transition): broken, looked at 8 times",
            "  ! Counter.Count dies: Int addition overflowed, on Count { id: \"\", by: 3479878695385726976 } from CounterState { count: 7786728566154084353 }, a state the rules allow",
            "      Story::new()",
            "          .clock(\"1995-08-06T19:06:13.890Z\")",
            "          // from CounterState { count: 7786728566154084353 }, a state the rules allow",
            "          .provide(Operator { admin: false })",
            "          .when(Count { id: \"\", by: 3479878695385726976 })  // dies: Int addition overflowed",
            "  12 sequences run",
        ]
        .join("\n")
    );
}
