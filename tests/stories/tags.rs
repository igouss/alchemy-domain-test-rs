//! A tag given apart from a variant's name (`#[message(tag = "..")]`) is
//! what the runtime knows an event by: a projection's `ON` and a rewrite's
//! `CHANGES` name variants, and reach the events tagged so.

use alchemy_domain_test::prelude::*;
use alchemy_domain_test::projection::{Input, StreamWrites};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Message)]
enum TabEvent {
    #[message(tag = "TabOpened")]
    Opened { by: String },
    #[message(tag = "TabNoted")]
    Noted { note: String },
}

#[derive(Debug)]
struct Tab;

impl Aggregate for Tab {
    const NAME: &'static str = "Tab";
    type State = Vec<String>;
    type Event = TabEvent;
    type Commands = (OpenTab, NoteTab);
    fn evolve(mut notes: Vec<String>, event: &TabEvent, _: &Envelope<'_>) -> Vec<String> {
        if let TabEvent::Noted { note } = event {
            notes.push(note.clone());
        }
        notes
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
struct OpenTab {
    id: String,
    by: String,
}

impl Command for OpenTab {
    const NAME: &'static str = "OpenTab";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}

impl Handles<OpenTab> for Tab {
    fn target(command: &OpenTab) -> String {
        command.id.clone()
    }
    fn decide(_: &Vec<String>, command: &OpenTab, _: &Cx<'_>) -> Result<Vec<TabEvent>, Never> {
        Ok(vec![TabEvent::Opened { by: command.by.clone() }])
    }
    fn reply(_: &Vec<String>, _: &OpenTab) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
struct NoteTab {
    id: String,
    note: String,
}

impl Command for NoteTab {
    const NAME: &'static str = "NoteTab";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}

impl Handles<NoteTab> for Tab {
    fn target(command: &NoteTab) -> String {
        command.id.clone()
    }
    fn decide(_: &Vec<String>, command: &NoteTab, _: &Cx<'_>) -> Result<Vec<TabEvent>, Never> {
        Ok(vec![TabEvent::Noted { note: command.note.clone() }])
    }
    fn reply(_: &Vec<String>, _: &NoteTab) {}
}

/// Who opened a tab, in the order the projection was given them.
#[derive(Debug, Default)]
struct Openers(RefCell<Vec<String>>);

/// Each opening, and only openings.
struct Openings(Rc<Openers>);

impl Projection for Openings {
    const NAME: &'static str = "Openings";
    fn sources(sources: &mut ProjectionSources<Self>) {
        sources.from::<Tab>();
    }
}

impl Projects<Tab> for Openings {
    const ON: Variants<TabEvent> = variants![TabEvent::Opened];

    fn project(&self, input: &Input<'_, Tab>, _: &mut StreamWrites) -> Result<(), Defect> {
        match input.event {
            TabEvent::Opened { by } => self.0.0.borrow_mut().push(by.clone()),
            TabEvent::Noted { note } => return Err(Defect::new(format!("given a note: {note}"))),
        }
        Ok(())
    }
}

/// Blanks every note, and only notes.
#[derive(Clone, Debug, PartialEq, Message)]
struct Hush;

impl Rewrite for Hush {
    const NAME: &'static str = "Hush";
    type Aggregate = Tab;
    const CHANGES: Variants<TabEvent> = variants![TabEvent::Noted];

    fn event(&self, event: &TabEvent, _: &Envelope<'_>) -> Option<TabEvent> {
        match event {
            TabEvent::Noted { .. } => Some(TabEvent::Noted { note: String::new() }),
            TabEvent::Opened { .. } => None,
        }
    }
}

fn tabs() -> InMemory {
    let model = Model::builder("Tabs")
        .aggregate(Tab)
        .projection(|resources| Openings(resources.shared()))
        .rewrite::<Hush>()
        .build()
        .expect("a model");
    InMemory::new(model)
}

#[test]
#[story]
fn a_projection_and_a_rewrite_reach_the_variants_they_name_by_their_tags() {
    let tab = Tab::at("t-1");
    Story::new()
        .when(OpenTab { id: "t-1", by: "sam" })
        .then(&tab, [TabEvent::Opened { by: "sam" }])
        .when(NoteTab { id: "t-1", note: "lunch" })
        .then(&tab, [TabEvent::Noted { note: "lunch" }])
        .rewrite(&tab, Hush)
        .state_is(&tab, |notes| *notes == [""])
        .resource::<Openers>(|openers| *openers.0.borrow() == ["sam"])
        .check_on(&tabs());
}
