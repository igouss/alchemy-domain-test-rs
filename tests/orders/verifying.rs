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

// A model whose policy removes, with a rewrite, part of what a command
// committed: what the search prints of a sequence is what committed and
// stayed, each event once.

/// A pad: each write is a scribble, then what was written.
#[derive(Debug)]
pub struct Pad;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum PadEvent {
    Scribbled,
    Wrote(u32),
}

impl Aggregate for Pad {
    const NAME: &'static str = "Pad";
    type State = u32;
    type Event = PadEvent;
    type Commands = Write;

    fn evolve(wrote: u32, event: &PadEvent, _: &Envelope<'_>) -> u32 {
        match event {
            PadEvent::Scribbled => wrote,
            PadEvent::Wrote(_) => wrote + 1,
        }
    }

    fn invariants() -> Vec<Invariant<u32>> {
        vec![Invariant::new("WritesOnce", |wrote| *wrote < 2)]
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Write(u32);

impl Command for Write {
    const NAME: &'static str = "Write";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Write> for Pad {
    fn target(_: &Write) -> String {
        "p".into()
    }
    fn decide(_: &u32, write: &Write, _: &Cx<'_>) -> Result<Vec<PadEvent>, Never> {
        Ok(vec![PadEvent::Scribbled, PadEvent::Wrote(write.0)])
    }
    fn reply(_: &u32, _: &Write) {}
}

/// Removes the scribbles.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Erase;

impl Rewrite for Erase {
    const NAME: &'static str = "Erase";
    type Aggregate = Pad;
    const CHANGES: Variants<PadEvent> = variants![PadEvent::Scribbled];

    fn event(&self, event: &PadEvent, _: &Envelope<'_>) -> Option<PadEvent> {
        (*event != PadEvent::Scribbled).then(|| event.clone())
    }
}

/// Asked before a scribble is erased: a stubbed call, so the printed story
/// asserts what committed.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct MayErase;

impl Operation for MayErase {
    const SYSTEM: &'static str = "Desk";
    const NAME: &'static str = "may_erase";
    type Output = ();
    type Error = Never;
}

/// Erases each scribble, once the desk says it may.
pub struct Tidy;

impl Policy for Tidy {
    const NAME: &'static str = "Tidy";
    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Pad>();
    }
}

impl Reacts<Pad> for Tidy {
    fn reacts_to(event: &PadEvent) -> bool {
        *event == PadEvent::Scribbled
    }

    async fn react(&self, cx: Effects, trigger: Trigger<Pad>) {
        let Ok(()) = cx.call(MayErase).await;
        drop(cx.rewrite(&trigger.source, Erase).await);
    }
}

#[test]
fn the_story_of_a_sequence_shows_each_event_that_stayed_once() {
    let model = Model::builder("Desk")
        .aggregate(Pad)
        .policy(|_| Tidy)
        .rewrite::<Erase>()
        .build()
        .expect("a model");
    let not = Verify::new(&InMemory::new(model).stub::<MayErase>())
        .commands([act(Write(1)), act(Write(2))])
        .answers::<MayErase>([Ok(())])
        .walks(0, 0)
        .run()
        .expect_err("a second write breaks the rule");
    // The first write's scribble was erased before the trace kept it; the
    // second's stays, its erasure refused (it would leave two writes).
    assert_eq!(
        not.message,
        [
            "Pad.WritesOnce (invariant) is broken: Pad/p is 2",
            "  The sequence that breaks it, as a story:",
            "    Story::new()",
            "        .when(Write(1))",
            "        .call::<MayErase>(|op| *op == MayErase)",
            "        .succeed::<MayErase>(())",
            "        .then(&Pad::at(\"p\"), [Wrote(1)])",
            "        .when(Write(1))",
            "        .call::<MayErase>(|op| *op == MayErase)",
            "        .succeed::<MayErase>(())",
            "        .then(&Pad::at(\"p\"), [Scribbled, Wrote(1)])",
            "",
            "  ✗ Pad.WritesOnce (invariant): broken, looked at 10 times",
            "  6 sequences run",
        ]
        .join("\n")
    );
}
