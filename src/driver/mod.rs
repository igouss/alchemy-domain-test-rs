//! A system under test behind a black-box boundary: what a
//! [`Spec`](crate::spec::Spec) runs against.
//!
//! A [`Driver`] is how a spec reaches the system it specifies, whatever
//! the system is: an in-memory service, a hexagonal app's ports, an HTTP
//! API, a SQL-backed CRUD service, or an event-sourced [`Model`](crate::model::Model)
//! run by a [`HostDriver`]. It starts a fresh, isolated session per run,
//! sends commands, asks queries, and moves the clock when the system lets
//! it. Nothing in it is about aggregates, events, views or sagas: a spec
//! observes only what a client of the system observes, its replies and the
//! answers to its queries.
//!
//! The trait is erased: commands and queries cross it as
//! [`Val`]s named by a [`CommandRef`] or a [`QueryRef`],
//! and each operation is a future, so a driver can do real I/O. Most
//! drivers are written with a [`DriverBuilder`], whose handlers take and
//! return the command's and the query's own types:
//!
//! ```
//! use alchemy_domain_test::prelude::*;
//! use std::collections::BTreeMap;
//!
//! #[derive(Clone, Debug, PartialEq, Message)]
//! struct AddTodo { id: String, title: String }
//! #[derive(Clone, Debug, PartialEq, Message)]
//! struct AlreadyAdded;
//! impl Command for AddTodo {
//!     const NAME: &'static str = "AddTodo";
//!     type Rejection = AlreadyAdded;
//!     type Reply = ();
//! }
//!
//! struct Titles;
//! impl Query for Titles {
//!     const NAME: &'static str = "Titles";
//!     type Input = ();
//!     type Output = Vec<String>;
//!     type Rejection = Never;
//! }
//!
//! /// The app: todos in a map, as a table would hold them.
//! let app = DriverBuilder::new(BTreeMap::<String, String>::new)
//!     .command::<AddTodo>(|todos, add, _| {
//!         if todos.contains_key(&add.id) {
//!             return Exit::Failure(AlreadyAdded);
//!         }
//!         todos.insert(add.id, add.title);
//!         Exit::Success(())
//!     })
//!     .query::<Titles>(|todos, (), _| Exit::Success(todos.values().cloned().collect()))
//!     .build()
//!     .expect("one handler each");
//!
//! Spec::new()
//!     .when(AddTodo { id: "t-1".into(), title: "milk".into() })
//!     .replied(())
//!     .query::<Titles>((), vec!["milk".to_string()])
//!     .check_on(&app);
//! ```

mod builder;
mod error;
mod handlers;
mod host;
mod refs;

pub use builder::DriverBuilder;
pub use error::{DriverError, DriverProblem};
pub use handlers::HandlerDriver;
pub use host::HostDriver;
pub use refs::{CommandRef, QueryRef};

use crate::dynamic::Val;
use crate::message::{Defect, Exit};
use crate::model::Services;
use crate::query::PageOptions;
use crate::time::Timestamp;
use std::future::{Future, ready};
use std::pin::Pin;
use std::time::Duration;

/// What a driver's operation is, until it ends: a future that may borrow
/// the driver and the session, and do real I/O. Await it on any executor;
/// a spec's `check_on` and `outcome_on` block on it on this thread.
pub type DriverFuture<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

/// A system under test, as a spec drives it: see [the module](self).
///
/// Every operation but [`start`](Self::start) runs in a session the driver
/// started, given as `&mut`: a run's steps run one after another. Each
/// ends as an [`Exit`]: `Success` with the reply or the answer,
/// `Failure` with the system's declared rejection, and `Die` with a
/// [`Defect`] for anything else (no handler for it, a value of another
/// type, a broken transport), which fails the spec's step.
pub trait Driver {
    /// What one run works in: fresh, isolated state (a new in-memory store,
    /// a new database schema, a new host), so no run sees another's.
    type Session;

    /// Start a session for one run of a spec.
    ///
    /// # Errors
    /// Why no session could be started (a model the host refuses, a
    /// database that cannot be reached): the spec fails with it before any step.
    fn start(&self) -> DriverFuture<'_, Result<Self::Session, Defect>>;

    /// Send a command, `value`, named by `command`, with the services a
    /// spec provided (who is sending, say): its reply, its rejection, or
    /// its defect. Everything the command sets off has run by the time it
    /// ends, as far as the system lets a client wait for it.
    fn send<'a>(
        &'a self,
        session: &'a mut Self::Session,
        command: &'a CommandRef,
        value: &'a Val,
        services: &'a Services,
    ) -> DriverFuture<'a, Exit<Val, Val>>;

    /// Ask a query, named by `query`, its `input`, with the services a
    /// spec provided: its answer, its rejection of the caller, or its
    /// defect. A query that answers pages answers the page `page` asks
    /// for, its `take` clamped by the driver to its own page sizes (as a
    /// paged query's implementation clamps it); one that answers a single
    /// result reads no page options.
    fn query<'a>(
        &'a self,
        session: &'a mut Self::Session,
        query: &'a QueryRef,
        input: &'a Val,
        page: &'a PageOptions,
        services: &'a Services,
    ) -> DriverFuture<'a, Exit<Val, Val>>;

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
        Box::pin(ready(Err(Defect::new(
            "the driver does not control its clock: it cannot set it",
        ))))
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
        Box::pin(ready(Err(Defect::new(
            "the driver does not control its clock: it cannot move it",
        ))))
    }
}
