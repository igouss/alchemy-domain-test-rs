//! Sealing, opening and shredding in server code (upstream's `vault.seal`,
//! `vault.open`, `vault.shred` and `settle`), and how a sealed value shows.

use alchemy_domain_test::saga::{Executes, Saga, SagaStatus};
use alchemy_domain_test::vault::Sealed;
use alchemy_domain_test::verify::Standing;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Handles, InMemory, Message, Model, Policy,
    Reacts, Story, Trigger, Verify, act, rule, story,
};
use std::convert::Infallible;

/// What a note sealed in server code opens to: as sealed, once its
/// subject's key is shredded, and sealed again after that.
#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct Opened {
    pub sealed: Option<String>,
    pub shredded: Option<String>,
    pub sealed_again: Option<String>,
}

/// Seals a note for its subject in server code, opens it, shreds the
/// subject's key, and seals the note again.
#[derive(Saga)]
#[saga(input = String, output = Opened)]
struct SealNote;

impl Executes<SealNote> for SealNote {
    async fn run(&self, cx: Effects, subject: String, note: String) -> Result<Opened, Infallible> {
        let sealed = Effects::seal(subject.as_str(), note.clone());
        let before = cx.open(&sealed);
        cx.shred(&subject).await;
        let again = Effects::seal(subject.as_str(), note);
        Ok(Opened { sealed: before, shredded: cx.open(&sealed), sealed_again: cx.open(&again) })
    }
}

/// Upstream: Vault.test.ts "a value sealed in server code opens, and not under another subject or a later key"
// Under the story's vault, upstream's `VaultTest`, a subject sealed for again
// stays shredded (docs/sealed-values-and-the-vault.md).
#[test]
#[story]
fn a_value_sealed_in_server_code_opens_until_its_key_is_shredded() {
    let model = Model::builder("Notes").saga(SealNote, |_| SealNote).build().expect("a model");
    let opened = Opened { sealed: Some("a note"), shredded: None, sealed_again: None };
    Story::new()
        .start(SealNote, "c-1", "a note".to_string())
        .saga(SealNote, "c-1", SagaStatus::Completed(opened))
        .check_on(&InMemory::new(model));
}

/// Settles a plain note and one already sealed, in server code, then
/// shreds their subject: the settled note no longer opens, as a plain one
/// would.
#[derive(Saga)]
#[saga(input = String, output = (Vec<Sealed<String>>, Option<String>))]
struct SettleNotes;

impl Executes<SettleNotes> for SettleNotes {
    async fn run(
        &self,
        cx: Effects,
        subject: String,
        note: String,
    ) -> Result<(Vec<Sealed<String>>, Option<String>), Infallible> {
        let kept = Sealed::in_test(subject.as_str(), "kept");
        let settled = Effects::settle(vec![Sealed::plain(subject.as_str(), note), kept]);
        cx.shred(&subject).await;
        let opened = cx.open(&settled[0]);
        Ok((settled, opened))
    }
}

// Upstream's `settle` (Vault.ts, Model.ts): what the runtime does to a
// command as it arrives, to any value.
#[test]
#[story]
fn settling_seals_each_plain_value_and_keeps_a_sealed_one() {
    let model =
        Model::builder("Notes").saga(SettleNotes, |_| SettleNotes).build().expect("a model");
    let sealed = |value: &str| Sealed::in_test("c-1", value);
    Story::new()
        .start(SettleNotes, "c-1", "a note".to_string())
        .saga(
            SettleNotes,
            "c-1",
            SagaStatus::Completed((vec![sealed("a note"), sealed("kept")], None)),
        )
        .check_on(&InMemory::new(model));
}

#[test]
fn a_sealed_value_shows_its_subject_and_how_it_is_held() {
    assert_eq!(
        format!("{:?}", Sealed::<&str>::plain("c-1", "Sam")),
        r#"Sealed { subject: "c-1", plain: "Sam" }"#
    );
    assert_eq!(
        format!("{:?}", Sealed::<&str>::in_test("c-1", "Sam")),
        r#"Sealed { subject: "c-1", clear: "Sam" }"#
    );
    assert!(Sealed::<i32>::plain("c-1", 1).is_plain());
    assert_ne!(Sealed::<i32>::plain("c-1", 1), Sealed::in_test("c-1", 1));
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum PersonEvent {
    Forgotten,
}

/// A person who can ask to be forgotten.
#[derive(Debug, Block)]
pub(super) struct Person;

impl Aggregate for Person {
    type State = ();
    type Event = PersonEvent;
    type Commands = Forget;
    fn evolve((): (), _: &PersonEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct Forget {
    pub id: String,
}

impl Handles<Forget> for Person {
    fn target(command: &Forget) -> String {
        command.id.clone()
    }
    fn decide((): &(), _: &Forget, _: &Cx<'_>) -> Result<Vec<PersonEvent>, Infallible> {
        Ok(vec![PersonEvent::Forgotten])
    }
}

/// Shreds the key of each person forgotten.
#[derive(Debug, Policy)]
#[policy(sources(Person))]
pub(super) struct ShredForgotten;

impl Reacts<Person> for ShredForgotten {
    async fn react(&self, cx: Effects, trigger: Trigger<Person>) {
        cx.shred(trigger.source.id()).await;
    }
}

#[test]
#[story]
fn a_rule_reads_which_keys_the_vault_has_shredded() {
    let model = Model::builder("People")
        .aggregate(Person)
        .policy(|_| ShredForgotten)
        .invariant("NoKeyIsShredded", rule!(|people| !people.vault().is_shredded("p-1")))
        .build()
        .expect("a model");
    let not = Verify::new(&InMemory::new(model))
        .commands([act(Forget { id: "p-1" })])
        .walks(0, 0)
        .run()
        .expect_err("forgetting p-1 shreds its key");
    assert_eq!(not.report().rules()[0].standing(), Standing::Broken);
}

#[derive(Saga)]
#[saga(input = String, output = (bool, Option<String>, Option<String>))]
struct TrySealAndReuse;

impl Executes<TrySealAndReuse> for TrySealAndReuse {
    async fn run(
        &self,
        cx: Effects,
        subject: String,
        note: String,
    ) -> Result<(bool, Option<String>, Option<String>), Infallible> {
        let first = cx.try_seal(subject.as_str(), note.as_str()).expect("initial seal succeeds");
        cx.shred(&subject).await;
        let refused = cx.try_seal::<&str>(subject.as_str(), note.as_str()).is_err();
        cx.shred_for_reuse(&subject).await;
        let again = cx.try_seal(subject.as_str(), note).expect("seal succeeds after reuse");
        Ok((refused, cx.open(&first), cx.open(&again)))
    }
}

#[test]
#[story]
fn effects_try_seal_refuses_shredded_subjects_until_shredded_for_reuse() {
    let model =
        Model::builder("Notes").saga(TrySealAndReuse, |_| TrySealAndReuse).build().expect("model");
    Story::new()
        .start(TrySealAndReuse, "c-1", "a note".to_string())
        .saga(TrySealAndReuse, "c-1", SagaStatus::Completed((true, None, Some("a note"))))
        .check_on(&InMemory::new(model));
}
