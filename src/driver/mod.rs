//! A system under test, as a story drives it: what a
//! [`Story`](crate::story::Story) runs on.
//!
//! A [`Driver`] is how a story reaches the system it specifies: the model
//! run in memory ([`InMemory`]), or an application behind its own ports
//! (an in-memory service, a hexagonal app's ports, an HTTP API, a
//! SQL-backed CRUD service) as an [`App`] drives it. It starts a fresh,
//! isolated session per run, sends commands, asks queries, and moves the
//! clock when the system lets it. A story of what a client does and sees
//! (`when`, `replied`, `rejected`, the queries, `provide`, `clock`,
//! `advance`, `holds`) runs on any driver; one that looks inside the model
//! (its events, states, views, calls and sagas) runs only in memory.
//!
//! An application implements [`App`], and [`Sends`] for each command it
//! takes and [`Asks`] for each query it answers, in its own types, as an
//! aggregate implements [`Handles`](crate::aggregate::Handles) for each of
//! its commands. [`AppDriver`] runs it, and holds the configuration each
//! run's app starts from (`AppDriver::new(config)`: a database's address,
//! a fixture), which [`App::start`] is given; an app that needs none is
//! configured with `()`. This one starts every run from a fixture, the
//! todos it holds before any step:
//!
//! ```
//! use alchemy_domain_test::driver::{App, AppDriver, Asks, Sends};
//! use alchemy_domain_test::model::Services;
//! use alchemy_domain_test::prelude::*;
//! use alchemy_domain_test::query::PageOptions;
//! use std::collections::BTreeMap;
//! use std::future::ready;
//!
//! #[derive(Clone, Debug, PartialEq, Message)]
//! struct AddTodo { id: String, title: String }
//! #[derive(Clone, Debug, PartialEq, Message)]
//! struct AlreadyAdded;
//! impl Command for AddTodo {
//!     const NAME: &'static str = "AddTodo";
//!     type Rejection = AlreadyAdded;
//!     type Reply = ();
//!     type Context = ();
//! }
//!
//! struct Titles;
//! impl Query for Titles {
//!     const NAME: &'static str = "Titles";
//!     type Input = ();
//!     type Output = Vec<String>;
//!     type Rejection = Never;
//!     type Context = ();
//! }
//!
//! /// The app: todos in a map, as a table would hold them.
//! struct Todos(BTreeMap<String, String>);
//!
//! impl App for Todos {
//!     /// The todos each run starts with, by id.
//!     type Config = BTreeMap<String, String>;
//!     type Commands = (AddTodo,);
//!     type Queries = (Titles,);
//!
//!     fn start(fixture: &BTreeMap<String, String>) -> impl Future<Output = Result<Todos, Defect>> {
//!         ready(Ok(Todos(fixture.clone())))
//!     }
//! }
//!
//! impl Sends<AddTodo> for Todos {
//!     fn send(&mut self, add: AddTodo, _: &Services) -> impl Future<Output = Exit<(), AlreadyAdded>> {
//!         ready(if self.0.contains_key(&add.id) {
//!             Exit::Failure(AlreadyAdded)
//!         } else {
//!             self.0.insert(add.id, add.title);
//!             Exit::Success(())
//!         })
//!     }
//! }
//!
//! impl Asks<Titles> for Todos {
//!     fn ask(&mut self, (): (), _: &PageOptions, _: &Services) -> impl Future<Output = Exit<Vec<String>, Never>> {
//!         ready(Exit::Success(self.0.values().cloned().collect()))
//!     }
//! }
//!
//! #[story]
//! fn main() {
//!     let fixture = BTreeMap::from([("t-0".to_string(), "bread".to_string())]);
//!     Story::new()
//!         .when(AddTodo { id: "t-1", title: "milk" })
//!         .replied(())
//!         .query(Titles, (), vec!["bread".to_string(), "milk".to_string()])
//!         .check_on(&AppDriver::<Todos>::new(fixture));
//! }
//! ```
//!
//! The trait itself is erased: commands and queries cross it as [`Val`]s
//! named by a [`Key`], and each operation is a future, so a driver can do
//! real I/O. A driver of a system defined at run time implements it
//! directly.

mod app;
mod in_memory;

pub use app::{App, AppDriver, Asks, Commands, Queries, Sends};
pub use in_memory::InMemory;

use crate::context::ContextKey;
use crate::dynamic::{Halt, Key, Val};
use crate::message::{Defect, Exit};
use crate::model::Services;
use crate::query::PageOptions;
use crate::story::{DynStory, run_session};
use crate::time::Timestamp;
use std::future::{Future, ready};
use std::pin::Pin;
use std::time::Duration;

/// What a driver's operation is, until it ends: a future that may borrow
/// the driver and the session, and do real I/O. Await it on any executor;
/// a story's `check_on` and `outcome_on` block on it on this thread.
pub type DriverFuture<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

/// Why a driver that does not control its system's clock fails a `clock` step.
const NO_CLOCK: &str = "the driver does not control its clock: it cannot set it";
/// Why a driver that does not control its system's clock fails an `advance` step.
const NO_ADVANCE: &str = "the driver does not control its clock: it cannot move it";

/// A system under test, as a story drives it: see [the module](self).
///
/// Every operation but [`start`](Self::start) runs in a session the driver
/// started, given as `&mut`: a run's steps run one after another. Each
/// ends as an [`Exit`]: `Success` with the reply or the answer,
/// `Failure` with the system's declared rejection, and `Die` with a
/// [`Defect`] for anything else (nothing takes the command, a value of
/// another type, a broken transport), which fails the story's step.
pub trait Driver {
    /// What one run works in: fresh, isolated state (a new in-memory store,
    /// a new database schema, a new host), so no run sees another's.
    type Session;

    /// Start a session for one run of a story.
    ///
    /// # Errors
    /// Why no session could be started (a model the host refuses, a
    /// database that cannot be reached): the story fails with it before any step.
    fn start(&self) -> DriverFuture<'_, Result<Self::Session, Defect>>;

    /// Send a command, `value`, named by `command`, with the services a
    /// story provided (who is sending, say): its reply, its rejection, or
    /// its defect. Everything the command sets off has run by the time it
    /// ends, as far as the system lets a client wait for it.
    fn send<'a>(
        &'a self,
        session: &'a mut Self::Session,
        command: &'a Key,
        value: &'a Val,
        services: &'a Services,
    ) -> DriverFuture<'a, Exit<Val, Val>>;

    /// Ask a query, named by `query`, its `input`, with the services a
    /// story provided: its answer, its rejection of the caller, or its
    /// defect. A query that answers pages answers the page `page` asks
    /// for, its `take` clamped by the driver to its own page sizes (as a
    /// paged query's implementation clamps it); one that answers a single
    /// result reads no page options.
    fn query<'a>(
        &'a self,
        session: &'a mut Self::Session,
        query: &'a Key,
        input: &'a Val,
        page: &'a PageOptions,
        services: &'a Services,
    ) -> DriverFuture<'a, Exit<Val, Val>>;

    /// The request contexts the command `command` declares, when the driver
    /// knows its commands' types ([`InMemory`] and [`AppDriver`] do): a
    /// [driver verification](crate::verify::OfDriver) sends each act with
    /// each value given of each. `None`, the default: it sends every
    /// command with every value given, the last of a type winning.
    fn declares(&self, _command: &Key) -> Option<Vec<ContextKey>> {
        None
    }

    /// Set the session's clock to `at`, and let what falls due by then run.
    ///
    /// # Errors
    /// The driver does not control its system's time (the default), or
    /// the clock cannot be set there (it only moves forward, say).
    fn set_clock<'a>(
        &'a self,
        _: &'a mut Self::Session,
        _: Timestamp,
    ) -> DriverFuture<'a, Result<(), Defect>> {
        Box::pin(ready(Err(Defect::new(NO_CLOCK))))
    }

    /// Move the session's clock forward by `by`, and let what falls due by then run.
    ///
    /// # Errors
    /// The driver does not control its system's time (the default).
    fn advance<'a>(
        &'a self,
        _: &'a mut Self::Session,
        _: Duration,
    ) -> DriverFuture<'a, Result<(), Defect>> {
        Box::pin(ready(Err(Defect::new(NO_ADVANCE))))
    }

    /// Run a story in a fresh session: each step through the operations
    /// above, as a client of the system takes them. A step that looks
    /// inside the model fails: only [`InMemory`] runs one, and it runs
    /// every story its own way.
    ///
    /// # Errors
    /// The first expectation that does not hold, with the whole story; or
    /// the session that could not start.
    fn run_story<'a>(&'a self, story: &'a DynStory) -> DriverFuture<'a, Result<(), Halt>>
    where
        Self: Sized,
    {
        Box::pin(async move { run_session(story, self).await.map_err(Halt::Failed) })
    }
}
