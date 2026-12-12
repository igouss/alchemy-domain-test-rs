//! What a driver is sent through the erased operations a story's run takes:
//! a value of another type than a command's or a query's input, and commands
//! and queries a driver of a system defined at run time names by name.

use super::sealed::Drives;
use super::{App, AppDriver, Asks, DriverFuture, Sends};
use crate::context::ContextKey;
use crate::dynamic::{Check, DynStory, Key, Val};
use crate::host::block_on;
use crate::message::{Defect, Exit, Never};
use crate::model::Services;
use crate::query::PageOptions;
use crate::time::Timestamp;
use alchemy_domain_derive::{Command, Message, Query};
use std::future::{Future, ready};
use std::time::Duration;

/// Takes a note.
#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Note;

/// How many notes it took.
#[derive(Query)]
#[query(output = usize)]
struct Notes;

/// An app that takes notes and counts them.
struct Notebook(usize);

impl App for Notebook {
    type Config = ();
    type Commands = (Note,);
    type Queries = (Notes,);

    fn start((): &()) -> impl Future<Output = Result<Notebook, Defect>> {
        ready(Ok(Notebook(0)))
    }
}

impl Sends<Note> for Notebook {
    fn send(&mut self, Note: Note, _: &Services) -> impl Future<Output = Exit<(), Never>> {
        self.0 += 1;
        ready(Exit::Success(()))
    }
}

impl Asks<Notes> for Notebook {
    fn ask(
        &mut self,
        (): (),
        _: &PageOptions,
        _: &Services,
    ) -> impl Future<Output = Exit<usize, Never>> {
        ready(Exit::Success(self.0))
    }
}

#[test]
fn a_value_of_another_type_dies() {
    let app = AppDriver::<Notebook>::default();
    let services = Services::default();
    let mut session = block_on(app.start()).expect("a session");
    let sent =
        block_on(app.send(&mut session, &Key::command::<Note>(), &Val::new(5_i64), &services));
    assert_eq!(sent, Exit::Die(Defect::new("Note was sent a i64")));
    let asked = block_on(app.query(
        &mut session,
        &Key::query::<Notes>(),
        &Val::new(5_i64),
        &PageOptions::new(),
        &services,
    ));
    assert_eq!(asked, Exit::Die(Defect::new("Notes was asked with another input type")));
}

/// A system that names what it is sent by name: it answers each command
/// with the command itself, and holds no clock.
struct Echo;

impl Drives for Echo {
    type Session = Vec<Val>;

    fn start(&self) -> DriverFuture<'_, Result<Vec<Val>, Defect>> {
        Box::pin(ready(Ok(Vec::new())))
    }

    fn send<'a>(
        &'a self,
        sent: &'a mut Vec<Val>,
        command: &'a Key,
        value: &'a Val,
        _: &'a Services,
    ) -> DriverFuture<'a, Exit<Val, Val>> {
        sent.push(value.clone());
        Box::pin(ready(match command.name().as_str() {
            "Ping" => Exit::Success(value.clone()),
            other => Exit::Failure(Val::new(format!("no {other}"))),
        }))
    }

    fn query<'a>(
        &'a self,
        sent: &'a mut Vec<Val>,
        query: &'a Key,
        _: &'a Val,
        _: &'a PageOptions,
        _: &'a Services,
    ) -> DriverFuture<'a, Exit<Val, Val>> {
        Box::pin(ready(match query.name().as_str() {
            "Sent" => Exit::Success(Val::new(sent.len())),
            other => Exit::Die(Defect::new(format!("no query {other}"))),
        }))
    }

    fn declares(&self, _: &Key) -> Option<Vec<ContextKey>> {
        None
    }

    fn set_clock<'a>(
        &'a self,
        _: &'a mut Vec<Val>,
        _: Timestamp,
    ) -> DriverFuture<'a, Result<(), Defect>> {
        Box::pin(ready(Err(Defect::new("Echo holds no clock"))))
    }

    fn advance<'a>(
        &'a self,
        _: &'a mut Vec<Val>,
        _: Duration,
    ) -> DriverFuture<'a, Result<(), Defect>> {
        Box::pin(ready(Err(Defect::new("Echo holds no clock"))))
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
struct Ping;

#[derive(Clone, Debug, PartialEq, Message)]
struct Pong;

#[test]
fn a_dynamic_story_names_what_it_sends_and_asks() {
    DynStory::black_box()
        .when(Val::new(Ping))
        .replied(Val::new(Ping))
        .when(Val::new(Pong))
        .rejected(Val::new("no Pong".to_string()))
        .query("Sent", Val::unit(), PageOptions::new(), Check::equals(Val::new(2_usize)))
        .check_on(&Echo);
}
