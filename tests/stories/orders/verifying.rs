//! `Verify` finds the shortest sequence that breaks a rule, and says what it
//! did not look at.

use super::{
    ConvertTrial, StartTrial, Trial, TrialEvent, start, trials,
    trials_whose_expiry_ignores_conversion,
};
use crate::printed::{failed_at, printed_stories};
use crate::snapshot::assert_snapshot;
use alchemy_domain_test::message::Variants;
use alchemy_domain_test::rewrite::Rewrite;
use alchemy_domain_test::saga::Operation;
use alchemy_domain_test::story::{ScriptStep, StepKind};
use alchemy_domain_test::verify::{Breach, Sequence, Standing};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Handles, InMemory, Invariant, Message, Model,
    Policy, Reacts, Story, Trigger, Verify, act, rule, story, variants,
};
use std::convert::Infallible;

#[test]
#[story]
fn verify_finds_the_sequence_that_breaks_a_rule() {
    let verify = |model: &InMemory| {
        Verify::new(model)
            .commands([act(start("t-1")), act(ConvertTrial { id: "t-1" })])
            .walks(20, 6)
            .run()
    };
    let report = verify(&InMemory::new(trials())).expect("the rule holds");
    assert_eq!(report.rules().len(), 1);
    assert_eq!(report.rules()[0].standing(), Standing::Checked);

    let buggy = InMemory::new(trials_whose_expiry_ignores_conversion());
    let not = verify(&buggy).expect_err("the planted bug is found");
    assert_eq!(
        not.report().rules()[0].breach().map(Breach::sequence).expect("the rule is broken"),
        &Sequence::Model {
            steps: vec![
                ScriptStep::When("StartTrial { id: \"t-1\", email: \"t-1@example.com\" }"),
                ScriptStep::Then {
                    aggregate: "Trial",
                    target: "t-1",
                    events: vec!["TrialEvent::Started { email: \"t-1@example.com\" }"],
                },
                ScriptStep::When("ConvertTrial { id: \"t-1\" }"),
                ScriptStep::Then {
                    aggregate: "Trial",
                    target: "t-1",
                    events: vec!["TrialEvent::Converted"]
                },
                ScriptStep::Clock("2026-01-15T00:00:00.000Z"),
                ScriptStep::Then {
                    aggregate: "Trial",
                    target: "t-1",
                    events: vec!["TrialEvent::Expired"]
                },
                ScriptStep::HoldsRule { owner: "Trial", rule: "AConvertedTrialNeverExpires" },
            ],
            out_of_order: false,
        }
    );
    assert_snapshot!("verify_finds_the_sequence_that_breaks_a_rule", not.message());
    assert_eq!(not.report().rules()[0].standing(), Standing::Broken);
    // The printed story, pasted, writes itself back as it printed, line for line, replays the
    // break (the planted bug expires the converted trial), and fails on the rule.
    let pasted = Story::new()
        .when(StartTrial { id: "t-1", email: "t-1@example.com" })
        .then(Trial::at("t-1"), [TrialEvent::Started { email: "t-1@example.com" }])
        .when(ConvertTrial { id: "t-1" })
        .then(Trial::at("t-1"), [TrialEvent::Converted])
        .clock("2026-01-15T00:00:00.000Z")
        .then(Trial::at("t-1"), [TrialEvent::Expired])
        .holds_rule("Trial", "AConvertedTrialNeverExpires");
    assert_eq!([pasted.to_string()], printed_stories(not.message()).as_slice());
    let failure = pasted.outcome_on(&buggy).expect_err("the converted trial expires");
    assert_eq!(failed_at(&failure), (7, StepKind::Holds, "Trial.AConvertedTrialNeverExpires"));
    assert_eq!(
        failure.reason(),
        "Holds: Trial.AConvertedTrialNeverExpires (transition) is broken after step 5: ExpireTrial { id: \"t-1\" } went from Trial/t-1 TrialState::Converted to Trial/t-1 TrialState::Expired"
    );
}

/// A value `Verify` is given of a request context no command declares
/// would reach none of them: it is refused.
#[test]
#[story]
fn a_context_no_command_declares_is_refused() {
    let model = InMemory::new(trials_whose_expiry_ignores_conversion());
    let not = Verify::new(&model)
        .commands([act(start("t-1")), act(ConvertTrial { id: "t-1" })])
        .provide(bank_domain::CurrentActor::Customer("sam"))
        .walks(0, 0)
        .run()
        .expect_err("no trial command declares an actor");
    assert_snapshot!("a_context_no_command_declares_is_refused", not.message());
}

#[test]
#[story]
fn verify_says_what_it_did_not_look_at() {
    let model = InMemory::new(trials());
    let not = Verify::new(&model).run().expect_err("no commands");
    assert_snapshot!("verify_says_what_it_did_not_look_at_not", not.message());
    let not = Verify::new(&model)
        .commands([act(ConvertTrial { id: "t-1" })])
        .run()
        .expect_err("nothing commits");
    assert_snapshot!("verify_says_what_it_did_not_look_at_not_2", not.message());
}

// A model whose policy removes, with a rewrite, part of what a command
// committed: what the search prints of a sequence is what committed and
// stayed, each event once.

/// A pad: each write is a scribble, then what was written.
#[derive(Debug, Block)]
pub(super) struct Pad;

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum PadEvent {
    Scribbled,
    Wrote(u32),
}

impl Aggregate for Pad {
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
        vec![Invariant::new("WritesOnce", rule!(|wrote| *wrote < 2))]
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct Write(u32);

impl Handles<Write> for Pad {
    fn target(_: &Write) -> String {
        "p".into()
    }
    fn decide(_: &u32, write: &Write, _: &Cx<'_>) -> Result<Vec<PadEvent>, Infallible> {
        Ok(vec![PadEvent::Scribbled, PadEvent::Wrote(write.0)])
    }
}

/// Removes the scribbles.
#[derive(Clone, Debug, PartialEq, Message, Block)]
pub(super) struct Erase;

impl Rewrite for Erase {
    type Aggregate = Pad;
    const CHANGES: Variants<PadEvent> = variants![PadEvent::Scribbled];

    fn event(&self, event: &PadEvent, _: &Envelope<'_>) -> Option<PadEvent> {
        (*event != PadEvent::Scribbled).then(|| event.clone())
    }
}

/// Asked before a scribble is erased: a stubbed call, so the printed story
/// asserts what committed.
#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct MayErase;

impl Operation for MayErase {
    const SYSTEM: &'static str = "Desk";
    const NAME: &'static str = "may_erase";
    type Output = ();
    type Error = Infallible;
}

/// Erases each scribble, once the desk says it may.
#[derive(Policy)]
#[policy(sources(Pad))]
pub(super) struct Tidy;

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
#[story]
fn the_story_of_a_sequence_shows_each_event_that_stayed_once() {
    let model = Model::builder("Desk")
        .aggregate(Pad)
        .policy(|_| Tidy)
        .rewrite::<Erase>()
        .build()
        .expect("a model");
    let desk = InMemory::new(model).stub::<MayErase>();
    let not = Verify::new(&desk)
        .commands([act(Write(1)), act(Write(2))])
        .answers::<MayErase>([Ok(())])
        .walks(0, 0)
        .run()
        .expect_err("a second write breaks the rule");
    // The first write's scribble was erased before the trace kept it; the
    // second's stays, its erasure refused (it would leave two writes).
    assert_snapshot!("the_story_of_a_sequence_shows_each_event_that_stayed_once", not.message());
    // Pasted, it replays the sequence, writes itself back as it printed, and fails on the rule.
    let pasted = Story::new()
        .when(Write(1))
        .call(MayErase)
        .succeed::<MayErase>(())
        .then(Pad::at("p"), [PadEvent::Wrote(1)])
        .when(Write(1))
        .call(MayErase)
        .succeed::<MayErase>(())
        .then(Pad::at("p"), [PadEvent::Scribbled, PadEvent::Wrote(1)])
        .holds_rule("Pad", "WritesOnce");
    assert_eq!([pasted.to_string()], printed_stories(not.message()).as_slice());
    let failure = pasted.outcome_on(&desk).expect_err("the second write is the pad's second");
    assert_eq!(failed_at(&failure), (9, StepKind::Holds, "Pad.WritesOnce"));
    assert_eq!(
        failure.reason(),
        "Holds: Pad.WritesOnce (invariant) is broken after step 5: Pad/p is 2"
    );
}
