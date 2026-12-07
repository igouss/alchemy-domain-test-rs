//! A notebook whose command carries sealed values deep inside it: every
//! plain one is sealed as the command arrives, and one made plain anywhere
//! else is never stored.

use alchemy_domain_test::dynamic::StreamRef;
use alchemy_domain_test::prelude::*;
use std::collections::BTreeMap;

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
struct Leaker;
impl Saga for Leaker {
    const NAME: &'static str = "Leaker";
    type Input = ();
    type Output = ();
    type Rejection = Never;
}

impl Executes<Leaker> for Leaker {
    async fn run(&self, cx: Effects, id: String, (): ()) -> Result<(), Never> {
        drop(cx.send(Leak { id }).await);
        Ok(())
    }
}

fn notebooks() -> Model {
    Model::builder("Notebooks")
        .aggregate(Notebook)
        .saga(Leaker, |_| Leaker)
        .build()
        .expect("the notebooks model is well defined")
}

const NEVER_SEALED: &str =
    "holds a value for n-1 that was never sealed: seal it with the Vault, or send it in a command";

#[test]
#[story]
fn every_plain_value_a_command_carries_is_sealed_wherever_it_is() {
    // Nothing on `Write` says where its sealed values are: its `Message` visits every field.
    let sheet = |line: fn(&str, String) -> Sealed<String>| {
        vec![Sheet(vec![
            Line::Private(line("n-1", "a secret".to_string())),
            Line::Public { text: "hello" },
        ])]
    };
    Story::new()
        .when(Write {
            id: "n-1",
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
        .check_on(&InMemory::new(notebooks()));
}

#[test]
#[story]
fn an_event_that_holds_a_value_made_plain_outside_a_command_is_never_stored() {
    let failure = Story::new()
        .when(Leak { id: "n-1" })
        .outcome_on(&InMemory::new(notebooks()))
        .expect_err("the leaked title is plain");
    assert_eq!(failure.reason(), format!("When: Unsealed: Written {NEVER_SEALED}"));
    assert_eq!(failure.events(), [(StreamRef::aggregate("Notebook", "n-1"), Vec::new())]);
}

#[test]
#[story]
fn a_saga_whose_command_records_a_plain_value_dies() {
    let failure = Story::new()
        .start(Leaker, "n-1", ())
        .outcome_on(&InMemory::new(notebooks()))
        .expect_err("the run dies");
    assert_eq!(
        failure.reason(),
        format!(
            "saga Leaker run n-1 died with Unsealed: Written {NEVER_SEALED}, which no step asserts"
        )
    );
}
