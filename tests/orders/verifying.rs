//! `Verify` finds the shortest sequence that breaks a rule, and says what it
//! did not look at.

use super::{
    ConvertTrial, EXPIRY_IGNORES_CONVERSION, StartTrial, Trial, TrialEvent, start, trial_started,
    trials,
};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::story::ScriptStep;
use alchemy_domain_test::verify::Standing;

#[test]
fn verify_finds_the_sequence_that_breaks_a_rule() {
    let story = Story::new(trials());
    let verify = || {
        Verify::new(&story)
            .commands([act(start("t-1")), act(ConvertTrial { id: "t-1".into() })])
            .walks(20, 6)
    };
    let report = verify().run().expect("the rule holds");
    assert_eq!(report.rules.len(), 1);
    assert_eq!(report.rules[0].standing, Standing::Checked);

    EXPIRY_IGNORES_CONVERSION.with(|flag| flag.set(true));
    let not = verify().run().expect_err("the planted bug is found");
    EXPIRY_IGNORES_CONVERSION.with(|flag| flag.set(false));
    assert_eq!(
        not.report.rules[0]
            .story
            .as_ref()
            .expect("the rule is broken"),
        &[
            ScriptStep::When("StartTrial { id: \"t-1\", email: \"t-1@example.com\" }".into()),
            ScriptStep::When("ConvertTrial { id: \"t-1\" }".into()),
            ScriptStep::Clock(Timestamp::parse("2026-01-15T00:00:00.000Z").expect("a time")),
        ]
    );
    assert_eq!(
        not.message,
        [
            "Trial.AConvertedTrialNeverExpires (transition) is broken: Trial/t-1 went from Converted to Expired",
            "  The sequence that breaks it, as a story:",
            "    story.scenario()",
            "        .when(StartTrial { id: \"t-1\", email: \"t-1@example.com\" })",
            "        .when(ConvertTrial { id: \"t-1\" })",
            "        .clock(Timestamp::parse(\"2026-01-15T00:00:00.000Z\").unwrap())",
            "",
            "  ✗ Trial.AConvertedTrialNeverExpires (transition): broken, looked at 106 times",
            "  26 sequences run",
        ]
        .join("\n")
    );
    assert_eq!(not.report.rules[0].standing, Standing::Broken);

    // The printed steps as a story replay the break (the planted bug expires
    // the converted trial). The clock line is pasted exactly as printed; the
    // commands' `String` fields need `.into()`, as printed commands always have.
    let t1 = Trial::at("t-1");
    EXPIRY_IGNORES_CONVERSION.with(|flag| flag.set(true));
    let replayed = story
        .scenario()
        .when(StartTrial {
            id: "t-1".into(),
            email: "t-1@example.com".into(),
        })
        .when(ConvertTrial { id: "t-1".into() })
        .clock(Timestamp::parse("2026-01-15T00:00:00.000Z").unwrap())
        .then(
            &t1,
            [
                trial_started("t-1"),
                TrialEvent::TrialConverted,
                TrialEvent::TrialExpired,
            ],
        )
        .outcome();
    EXPIRY_IGNORES_CONVERSION.with(|flag| flag.set(false));
    replayed.expect("the pasted steps replay the break");
}

#[test]
fn verify_says_what_it_did_not_look_at() {
    let story = Story::new(trials());
    let not = Verify::new(&story).run().expect_err("no commands");
    assert_eq!(
        not.message,
        [
            "no commands were given: name the commands callers can send with .commands([act(...)])",
            "",
            "  ? Trial.AConvertedTrialNeverExpires (transition): unseen, looked at 0 times",
            "  0 sequences run",
        ]
        .join("\n")
    );
    let not = Verify::new(&story)
        .commands([act(ConvertTrial { id: "t-1".into() })])
        .run()
        .expect_err("nothing commits");
    assert_eq!(
        not.message,
        [
            "Trial.AConvertedTrialNeverExpires (transition) was never looked at: no command given reaches its aggregate",
            "",
            "  ? Trial.AConvertedTrialNeverExpires (transition): unseen, looked at 0 times",
            "  202 sequences run",
        ]
        .join("\n")
    );
}
