//! The vault: upstream's Vault.test.ts and Address.test.ts stories. A
//! command's plain value is sealed as it arrives, wherever it is in the
//! command; an event that holds one made any other way is never stored
//! (upstream's `Unsealed`); a query opens it where it is served; shredding the
//! subject's key leaves every copy unreadable and changes no stored event.

use alchemy_domain_test::dynamic::StreamRef;
use alchemy_domain_test::prelude::*;
use people_domain::*;
use std::collections::BTreeMap;

fn set_address(customer: &str, address: Address) -> SetAddress {
    SetAddress {
        customer_id: customer.into(),
        address,
    }
}

fn of(customer: &str) -> OfCustomer {
    OfCustomer {
        customer_id: customer.into(),
    }
}

#[test]
fn an_address_is_recorded_sealed_and_stops_opening_once_its_key_is_shredded() {
    let contact = ContactDetails::at("c-1");
    let sealed = Sealed::in_test("c-1", "1 Main St".into());
    Story::new(people())
        .scenario()
        .provide(CurrentActor::Customer("c-1".into()))
        .when(set_address("c-1", Sealed::plain("c-1", "1 Main St".into())))
        .then(
            &contact,
            [ContactEvent::AddressSet {
                address: sealed.clone(),
            }],
        )
        .query::<CustomerAddress>(of("c-1"), Some("1 Main St".into()))
        .shred("c-1")
        // The event and the state are what they were. Only the key is gone.
        .state(
            &contact,
            Contact {
                address: Some(sealed),
            },
        )
        .query::<CustomerAddress>(of("c-1"), None)
        .check();
}

#[test]
fn an_address_sealed_under_someone_elses_key_is_refused() {
    let contact = ContactDetails::at("c-1");
    Story::new(people())
        .scenario()
        .provide(CurrentActor::Customer("c-1".into()))
        .when(set_address("c-1", Sealed::plain("c-2", "2 Side St".into())))
        .rejected(NotYourAddress)
        .then_nothing(&contact)
        .check();
}

#[test]
fn a_plain_value_is_not_what_the_vault_seals() {
    let contact = ContactDetails::at("c-1");
    let failure = Story::new(people())
        .scenario()
        .when(set_address("c-1", Sealed::plain("c-1", "1 Main St".into())))
        .then(
            &contact,
            [ContactEvent::AddressSet {
                address: Sealed::plain("c-1", "1 Main St".into()),
            }],
        )
        .outcome()
        .expect_err("the stored address is sealed");
    assert_eq!(failure.step(), 2, "{failure}");
}

#[test]
fn a_saga_shreds_a_key_and_nothing_sealed_for_the_subject_opens_again() {
    let set = |customer: &str, address: &str| ContactEvent::AddressSet {
        address: Sealed::in_test(customer, address.into()),
    };
    Story::new(people())
        .scenario()
        .given(&ContactDetails::at("c-1"), [set("c-1", "1 Main St")])
        .given(&ContactDetails::at("c-2"), [set("c-2", "2 Side St")])
        .start::<ForgetCustomer>("c-1", ())
        .saga::<ForgetCustomer>("c-1", SagaStatus::Completed(()))
        .query::<CustomerAddress>(of("c-1"), None)
        // Another subject's key is untouched.
        .query::<CustomerAddress>(of("c-2"), Some("2 Side St".into()))
        .check();
}

/// Seals a note for its subject in server code, and opens it.
#[derive(Default)]
struct SealNote;

impl Saga for SealNote {
    const NAME: &'static str = "SealNote";
    type Input = String;
    type Output = (Option<String>, Option<String>);
    type Rejection = Never;

    async fn run(
        &self,
        cx: Effects,
        subject: String,
        note: String,
    ) -> Result<(Option<String>, Option<String>), Never> {
        let sealed = cx.seal(&subject, note);
        let before = cx.open(&sealed);
        cx.shred(&subject).await;
        Ok((before, cx.open(&sealed)))
    }
}

#[test]
fn a_value_sealed_in_server_code_opens_until_its_key_is_shredded() {
    let model = Model::builder("Notes")
        .saga::<SealNote>()
        .build()
        .expect("a model");
    Story::new(model)
        .scenario()
        .start::<SealNote>("c-1", "a note".to_string())
        .saga::<SealNote>(
            "c-1",
            SagaStatus::Completed((Some("a note".to_string()), None)),
        )
        .check();
}

/// Settles a plain note and one already sealed, in server code, then
/// shreds their subject: the settled note no longer opens, as a plain one
/// would.
#[derive(Default)]
struct SettleNotes;

impl Saga for SettleNotes {
    const NAME: &'static str = "SettleNotes";
    type Input = String;
    type Output = (Vec<Sealed<String>>, Option<String>);
    type Rejection = Never;

    async fn run(&self, cx: Effects, subject: String, note: String) -> Result<Self::Output, Never> {
        let kept = Sealed::in_test(&subject, "kept".to_string());
        let settled = cx.settle(vec![Sealed::plain(&subject, note), kept]);
        cx.shred(&subject).await;
        let opened = cx.open(&settled[0]);
        Ok((settled, opened))
    }
}

// Upstream's `settle` (Vault.ts, Model.ts): what the runtime does to a
// command as it arrives, to any value.
#[test]
fn settling_seals_each_plain_value_and_keeps_a_sealed_one() {
    let model = Model::builder("Notes")
        .saga::<SettleNotes>()
        .build()
        .expect("a model");
    let sealed = |value: &str| Sealed::in_test("c-1", value.to_string());
    Story::new(model)
        .scenario()
        .start::<SettleNotes>("c-1", "a note".to_string())
        .saga::<SettleNotes>(
            "c-1",
            SagaStatus::Completed((vec![sealed("a note"), sealed("kept")], None)),
        )
        .check();
}

#[test]
fn a_sealed_value_shows_its_subject_and_how_it_is_held() {
    assert_eq!(
        format!("{:?}", Sealed::plain("c-1", "Sam")),
        r#"Sealed { subject: "c-1", plain: "Sam" }"#
    );
    assert_eq!(
        format!("{:?}", Sealed::in_test("c-1", "Sam")),
        r#"Sealed { subject: "c-1", clear: "Sam" }"#
    );
    assert!(Sealed::plain("c-1", 1).is_plain());
    assert_ne!(Sealed::plain("c-1", 1), Sealed::in_test("c-1", 1));
}

/// A line of a notebook: sealed under its writer's key, or open.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum Line {
    Private(Sealed<String>),
    Public { text: String },
}

/// A sheet of lines, of any kind.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Sheet<L>(pub Vec<L>);

/// Write in a notebook: a title, and sheets of lines.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Write {
    pub id: String,
    pub title: Option<Sealed<String>>,
    pub sheets: Vec<Sheet<Line>>,
    pub tags: BTreeMap<String, Sealed<String>>,
}

/// Write a title made plain in `decide`, not carried by the command.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Leak {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum NotebookEvent {
    Written {
        title: Option<Sealed<String>>,
        sheets: Vec<Sheet<Line>>,
        tags: BTreeMap<String, Sealed<String>>,
    },
}

/// A notebook records what is written in it, as it is.
#[derive(Debug)]
pub struct Notebook;
impl Aggregate for Notebook {
    const NAME: &'static str = "Notebook";
    type State = ();
    type Event = NotebookEvent;
    type Commands = (Write, Leak);
    fn evolve((): (), _: &NotebookEvent, _: &Envelope<'_>) {}
}

impl Command for Write {
    const NAME: &'static str = "Write";
    type Rejection = Never;
    type Reply = ();
}
impl Handles<Write> for Notebook {
    fn target(command: &Write) -> String {
        command.id.clone()
    }
    fn decide((): &(), command: &Write, _: &Cx<'_>) -> Result<Vec<NotebookEvent>, Never> {
        Ok(vec![NotebookEvent::Written {
            title: command.title.clone(),
            sheets: command.sheets.clone(),
            tags: command.tags.clone(),
        }])
    }
    fn reply((): &(), _: &Write) {}
}

impl Command for Leak {
    const NAME: &'static str = "Leak";
    type Rejection = Never;
    type Reply = ();
}
impl Handles<Leak> for Notebook {
    fn target(command: &Leak) -> String {
        command.id.clone()
    }
    fn decide((): &(), command: &Leak, _: &Cx<'_>) -> Result<Vec<NotebookEvent>, Never> {
        Ok(vec![NotebookEvent::Written {
            title: Some(Sealed::plain(&command.id, "leaked".to_string())),
            sheets: Vec::new(),
            tags: BTreeMap::new(),
        }])
    }
    fn reply((): &(), _: &Leak) {}
}

/// Sends `Leak` for its key.
#[derive(Default)]
struct Leaker;
impl Saga for Leaker {
    const NAME: &'static str = "Leaker";
    type Input = ();
    type Output = ();
    type Rejection = Never;
    async fn run(&self, cx: Effects, id: String, (): ()) -> Result<(), Never> {
        drop(cx.send(Leak { id }).await);
        Ok(())
    }
}

fn notebooks() -> Model {
    Model::builder("Notebooks")
        .aggregate::<Notebook>()
        .saga::<Leaker>()
        .build()
        .expect("the notebooks model is well defined")
}

const NEVER_SEALED: &str =
    "holds a value for n-1 that was never sealed: seal it with the Vault, or send it in a command";

#[test]
fn every_plain_value_a_command_carries_is_sealed_wherever_it_is() {
    // Nothing on `Write` says where its sealed values are: its `Message` visits every field.
    let sheet = |line: fn(&str, String) -> Sealed<String>| {
        vec![Sheet(vec![
            Line::Private(line("n-1", "a secret".to_string())),
            Line::Public {
                text: "hello".to_string(),
            },
        ])]
    };
    Story::new(notebooks())
        .scenario()
        .when(Write {
            id: "n-1".to_string(),
            title: Some(Sealed::plain("n-1", "Diary".to_string())),
            sheets: sheet(|subject, value| Sealed::plain(subject, value)),
            tags: BTreeMap::from([("mood".to_string(), Sealed::plain("n-1", "calm".to_string()))]),
        })
        .then(
            &Notebook::at("n-1"),
            [NotebookEvent::Written {
                title: Some(Sealed::in_test("n-1", "Diary".to_string())),
                sheets: sheet(|subject, value| Sealed::in_test(subject, value)),
                tags: BTreeMap::from([(
                    "mood".to_string(),
                    Sealed::in_test("n-1", "calm".to_string()),
                )]),
            }],
        )
        .check();
}

#[test]
fn an_event_that_holds_a_value_made_plain_outside_a_command_is_never_stored() {
    let failure = Story::new(notebooks())
        .scenario()
        .when(Leak {
            id: "n-1".to_string(),
        })
        .outcome()
        .expect_err("the leaked title is plain");
    assert_eq!(
        failure.reason(),
        format!("When: Unsealed: Written {NEVER_SEALED}")
    );
    assert_eq!(
        failure.events(),
        [(StreamRef::aggregate("Notebook", "n-1"), Vec::new())]
    );
}

#[test]
fn history_that_holds_a_plain_value_fails_the_given() {
    let failure = Story::new(people())
        .scenario()
        .given(
            &ContactDetails::at("c-1"),
            [ContactEvent::AddressSet {
                address: Sealed::plain("c-1", "1 Main St".into()),
            }],
        )
        .outcome()
        .expect_err("the given address is plain");
    assert_eq!(
        failure.reason(),
        "Given: Unsealed: AddressSet holds a value for c-1 that was never sealed: seal it with the Vault, or send it in a command"
    );
}

#[test]
fn a_saga_whose_command_records_a_plain_value_dies() {
    let failure = Story::new(notebooks())
        .scenario()
        .start::<Leaker>("n-1", ())
        .outcome()
        .expect_err("the run dies");
    assert_eq!(
        failure.reason(),
        format!(
            "saga Leaker run n-1 died with Unsealed: Written {NEVER_SEALED}, which no step asserts"
        )
    );
}
