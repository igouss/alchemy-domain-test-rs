//! A system under test, as a story drives it: what a
//! [`Story`](crate::Story) runs on.
//!
//! A [`Driver`] is the model run in memory ([`InMemory`](crate::InMemory)), or
//! an application behind its own ports (an in-memory service, a hexagonal
//! app's ports, an HTTP API) as an [`AppDriver`] runs it. Each run of a story
//! is given a fresh, isolated session. A story of what a client does and sees
//! runs on any driver; one that looks inside the model (its events, states,
//! views, calls and sagas) runs only in memory.
//!
//! An application implements [`App`], and [`Sends`] for each command it
//! takes and [`Asks`] for each query it answers, in its own types, as an
//! aggregate implements [`Handles`](crate::Handles) for each of its commands.
//!
//! # Examples
//!
//! An app that keeps its todos in a table it reaches through async calls, as
//! it would a database, each run started from a fixture:
//!
//! ```
//! use alchemy_domain_test::driver::{App, AppDriver, Asks, Driver, Sends};
//! use alchemy_domain_test::model::Services;
//! use alchemy_domain_test::prelude::*;
//! use alchemy_domain_test::query::{PageOptions, Query};
//! use std::collections::BTreeMap;
//! use std::convert::Infallible;
//! # /// A table behind an async client.
//! # struct Table(BTreeMap<String, String>);
//! # impl Table {
//! #     async fn open(rows: BTreeMap<String, String>) -> Result<Table, Defect> { Ok(Table(rows)) }
//! #     async fn insert(&mut self, id: String, title: String) -> bool {
//! #         let new = !self.0.contains_key(&id);
//! #         if new { self.0.insert(id, title); }
//! #         new
//! #     }
//! #     async fn titles(&self) -> Vec<String> { self.0.values().cloned().collect() }
//! # }
//!
//! #[derive(Clone, Debug, PartialEq, Message, Command)]
//! #[command(rejection = AlreadyAdded)]
//! struct AddTodo { id: String, title: String }
//! #[derive(Clone, Debug, PartialEq, Message)]
//! struct AlreadyAdded;
//!
//! #[derive(Query)]
//! #[query(output = Vec<String>)]
//! struct Titles;
//!
//! struct Todos { table: Table }
//!
//! impl App for Todos {
//!     /// The todos each run starts with, by id.
//!     type Config = BTreeMap<String, String>;
//!     type Commands = (AddTodo,);
//!     type Queries = (Titles,);
//!
//!     async fn start(fixture: &BTreeMap<String, String>) -> Result<Todos, Defect> {
//!         Ok(Todos { table: Table::open(fixture.clone()).await? })
//!     }
//! }
//!
//! impl Sends<AddTodo> for Todos {
//!     async fn send(&mut self, add: AddTodo, _: &Services) -> Exit<(), AlreadyAdded> {
//!         if self.table.insert(add.id, add.title).await {
//!             Exit::Success(())
//!         } else {
//!             Exit::Failure(AlreadyAdded)
//!         }
//!     }
//! }
//!
//! impl Asks<Titles> for Todos {
//!     async fn ask(&mut self, (): (), _: &PageOptions, _: &Services) -> Exit<Vec<String>, Infallible> {
//!         Exit::Success(self.table.titles().await)
//!     }
//! }
//!
//! /// What a client sees of a todo added twice, on any driver of a list that starts with bread.
//! #[story]
//! fn adding_twice(todos: &impl Driver) {
//!     Story::new()
//!         .when(AddTodo { id: "t-1", title: "milk" })
//!         .replied(())
//!         .when(AddTodo { id: "t-1", title: "eggs" })
//!         .rejected(AlreadyAdded)
//!         .query(Titles, (), vec!["bread".to_string(), "milk".to_string()])
//!         .check_on(todos);
//! }
//!
//! let fixture = BTreeMap::from([("t-0".to_string(), "bread".to_string())]);
//! adding_twice(&AppDriver::<Todos>::new(fixture));
//! ```

mod app;
pub(crate) mod in_memory;
#[cfg(test)]
mod tests;
#[cfg(feature = "wire")]
mod wire;

pub use app::{App, AppDriver, Asks, Sends};
#[cfg(feature = "wire")]
pub use wire::{
    ContextEncodeError, FromJson, NoRejection, WireContext, WireDriver, WireRejection,
    WireTransport,
};

use std::future::Future;
use std::pin::Pin;

/// What a driver's operation is, until it ends: a future that may borrow
/// the driver and the session, and do real I/O. Await it on any executor;
/// a story's `check_on` and `outcome_on` block on it on this thread.
pub(crate) type DriverFuture<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

/// A system under test, as a story drives it: [`InMemory`](crate::InMemory), or an
/// application through [`App`], as [`AppDriver`] runs it. See [the module's
/// example](crate::driver#examples).
pub trait Driver: sealed::Drives {}

impl<D: sealed::Drives> Driver for D {}

/// What a driver does as a story's run drives it, and why no other crate
/// implements one (the sealed-trait pattern: the trait is public, the
/// module that holds it is not).
pub(crate) mod sealed {
    use super::DriverFuture;
    use crate::Timestamp;
    use crate::context::ContextKey;
    use crate::dynamic::{Halt, Key, Val};
    use crate::model::Services;
    use crate::query::PageOptions;
    use crate::story::{DynStory, run_session};
    use crate::{Defect, Exit};
    use std::time::Duration;

    /// Every operation but [`start`](Self::start) runs in a session the
    /// driver started, given as `&mut`: a run's steps run one after another.
    /// Each ends as an [`Exit`]: `Success` with the reply or the answer,
    /// `Failure` with the system's declared rejection, and `Die` with a
    /// [`Defect`] for anything else (nothing takes the command, a value of
    /// another type, a broken transport), which fails the story's step.
    pub trait Drives {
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
        /// story provided (who is sending, say). Everything the command sets off
        /// has run by the time it ends, as far as the system lets a client wait for it.
        fn send<'a>(
            &'a self,
            session: &'a mut Self::Session,
            command: &'a Key,
            value: &'a Val,
            services: &'a Services,
        ) -> DriverFuture<'a, Exit<Val, Val>>;

        /// Ask a query, named by `query`, its `input`, with the services a
        /// story provided. A query that answers pages answers the page `page` asks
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

        /// The request contexts the command `command` declares: a
        /// [driver verification](crate::verify::OfDriver) sends each act with each value given
        /// of each.
        fn declares(&self, command: &Key) -> Vec<ContextKey>;

        /// Set the session's clock to `at`, and let what falls due by then run.
        ///
        /// # Errors
        /// The driver does not control its system's time, or the clock cannot
        /// be set there (it only moves forward, say).
        fn set_clock<'a>(
            &'a self,
            session: &'a mut Self::Session,
            at: Timestamp,
        ) -> DriverFuture<'a, Result<(), Defect>>;

        /// Move the session's clock forward by `by`, and let what falls due by then run.
        ///
        /// # Errors
        /// The driver does not control its system's time.
        fn advance<'a>(
            &'a self,
            session: &'a mut Self::Session,
            by: Duration,
        ) -> DriverFuture<'a, Result<(), Defect>>;

        /// Tear down a session after a story or verification trace finishes.
        fn stop(&self, _session: Self::Session) -> DriverFuture<'_, ()> {
            Box::pin(std::future::ready(()))
        }

        /// Run a story in a fresh session: each step through the operations
        /// above, as a client of the system takes them. A step that looks
        /// inside the model fails: only [`InMemory`](crate::InMemory) runs one,
        /// and it runs every story its own way.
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
}
