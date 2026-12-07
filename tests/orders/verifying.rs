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
#[story]
fn verify_finds_the_sequence_that_breaks_a_rule() {
    let model = InMemory::new(trials());
    let verify = || {
        Verify::new(&model)
            .commands([act(start("t-1")), act(ConvertTrial { id: "t-1" })])
            .walks(20, 6)
    };
    let report = verify().run().expect("the rule holds");
    assert_eq!(report.rules.len(), 1);
    assert_eq!(report.rules[0].standing, Standing::Checked);

    EXPIRY_IGNORES_CONVERSION.with(|flag| flag.set(true));
    let not = verify().run().expect_err("the planted bug is found");
    EXPIRY_IGNORES_CONVERSION.with(|flag| flag.set(false));
    assert_eq!(
        not.report.rules[0].story.as_ref().expect("the rule is broken"),
        &[
            ScriptStep::When("StartTrial { id: \"t-1\", email: \"t-1@example.com\" }"),
            ScriptStep::When("ConvertTrial { id: \"t-1\" }"),
            ScriptStep::Clock("2026-01-15T00:00:00.000Z"),
        ]
    );
    assert_eq!(
        not.message,
        [
            "Trial.AConvertedTrialNeverExpires (transition) is broken: Trial/t-1 went from Converted to Expired",
            "  The sequence that breaks it, as a story:",
            "    Story::new()",
            "        .when(StartTrial { id: \"t-1\", email: \"t-1@example.com\" })",
            "        .when(ConvertTrial { id: \"t-1\" })",
            "        .clock(\"2026-01-15T00:00:00.000Z\")",
            "",
            "  ✗ Trial.AConvertedTrialNeverExpires (transition): broken, looked at 106 times",
            "  26 sequences run",
        ]
        .join("\n")
    );
    assert_eq!(not.report.rules[0].standing, Standing::Broken);

    // The printed story, pasted (its four lines), reads as it printed and
    // replays the break: the planted bug expires the converted trial.
    let pasted = Story::new()
        .when(StartTrial { id: "t-1", email: "t-1@example.com" })
        .when(ConvertTrial { id: "t-1" })
        .clock("2026-01-15T00:00:00.000Z");
    let written: Vec<String> =
        (pasted.to_string().lines()).map(|line| format!("    {line}")).collect();
    assert!(not.message.contains(&written.join("\n")), "{}", not.message);
    let t1 = Trial::at("t-1");
    let expired = [trial_started("t-1"), TrialEvent::TrialConverted, TrialEvent::TrialExpired];
    EXPIRY_IGNORES_CONVERSION.with(|flag| flag.set(true));
    let replayed = pasted.then(&t1, expired).outcome_on(&model);
    EXPIRY_IGNORES_CONVERSION.with(|flag| flag.set(false));
    replayed.expect("the pasted steps replay the break");
}

#[test]
#[story]
fn a_service_verify_provides_starts_the_story_it_prints() {
    use bank_domain::CurrentActor::{self, Customer};
    let model = InMemory::new(trials());
    EXPIRY_IGNORES_CONVERSION.with(|flag| flag.set(true));
    let not = Verify::new(&model)
        .commands([act(start("t-1")), act(ConvertTrial { id: "t-1" })])
        .provide(CurrentActor::Customer("sam"))
        .walks(0, 0)
        .run()
        .expect_err("the planted bug is found");
    EXPIRY_IGNORES_CONVERSION.with(|flag| flag.set(false));
    // The story printed, pasted: it provides what Verify did.
    let pasted = Story::new()
        .provide(Customer("sam"))
        .when(StartTrial { id: "t-1", email: "t-1@example.com" })
        .when(ConvertTrial { id: "t-1" })
        .clock("2026-01-15T00:00:00.000Z");
    let written: Vec<String> =
        (pasted.to_string().lines()).map(|line| format!("    {line}")).collect();
    assert!(not.message.contains(&written.join("\n")), "{}", not.message);
}

#[test]
#[story]
fn verify_says_what_it_did_not_look_at() {
    let model = InMemory::new(trials());
    let not = Verify::new(&model).run().expect_err("no commands");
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
    let not = Verify::new(&model)
        .commands([act(ConvertTrial { id: "t-1" })])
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
