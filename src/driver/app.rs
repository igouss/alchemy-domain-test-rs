//! An application under test, driven through its own ports: the traits its
//! author implements, and the driver that runs them.

use crate::aggregate::Command;
use crate::context::{Context, ContextKey};
use crate::dynamic::{Key, Val};
use crate::message::{Defect, Exit, Message};
use crate::model::Services;
use crate::query::{PageOptions, Query};
use crate::time::Timestamp;
use std::fmt;
use std::future::{Future, ready};
use std::time::Duration;

use super::DriverFuture;
use super::sealed::Drives;

/// Why an app that does not control its clock fails a `clock` step.
const NO_CLOCK: &str = "the driver does not control its clock: it cannot set it";
/// Why an app that does not control its clock fails an `advance` step.
const NO_ADVANCE: &str = "the driver does not control its clock: it cannot move it";

/// An application under test: one value per run of a story, fresh and
/// isolated (an empty store, a new schema), started from the configuration
/// its [`AppDriver`] holds (a store's address, a fixture). It lists the
/// commands it takes and the queries it answers, each with its [`Sends`] or
/// [`Asks`] impl, as an aggregate lists its commands. A command listed
/// without its impl does not compile:
///
/// ```compile_fail,E0277
/// use alchemy_domain_test::driver::{App, Sends};
/// use alchemy_domain_test::model::Services;
/// use alchemy_domain_test::prelude::*;
/// use std::future::ready;
///
/// #[derive(Clone, Debug, PartialEq, Message, Command)]
/// struct Ping;
///
/// struct Forgetful;
///
/// impl App for Forgetful {
///     type Config = ();
///     type Commands = (Ping,);
///     type Queries = ();
///     fn start((): &()) -> impl Future<Output = Result<Forgetful, Defect>> {
///         ready(Ok(Forgetful))
///     }
/// }
/// ```
///
/// Its methods return futures: an app that does I/O writes them as
/// `async fn`s that await it, and one with nothing to await returns its
/// answer at once, `fn .. -> impl Future<Output = ..> { ready(..) }`
/// ([`std::future::ready`]). See [the module](super) for an example.
pub trait App: Sized + 'static {
    /// What every run's app is started from: `()` for an app that needs nothing.
    type Config: 'static;
    /// The commands it takes: a tuple, `(AddTodo, CompleteTodo)`.
    type Commands: Commands<Self>;
    /// The queries it answers: a tuple, `(TodoById, Todos)`.
    type Queries: Queries<Self>;

    /// A fresh app for one run of a story, started from `config`.
    ///
    /// # Errors
    /// Why it could not start (a database that cannot be reached): the story
    /// fails with it before any step.
    fn start(config: &Self::Config) -> impl Future<Output = Result<Self, Defect>>;

    /// Set the clock it reads to the time given, for a story's `clock` step.
    ///
    /// # Errors
    /// It does not control its clock (the default), or cannot set it there.
    fn set_clock(&mut self, _: Timestamp) -> impl Future<Output = Result<(), Defect>> {
        ready(Err(Defect::new(NO_CLOCK)))
    }

    /// Move the clock it reads forward, for a story's `advance` step.
    ///
    /// # Errors
    /// It does not control its clock (the default).
    fn advance(&mut self, _: Duration) -> impl Future<Output = Result<(), Defect>> {
        ready(Err(Defect::new(NO_ADVANCE)))
    }
}

/// The app takes the command `C`: its reply, its rejection, or its defect.
pub trait Sends<C: Command>: App {
    /// Take the command, with the services a story provided (who is sending).
    fn send(
        &mut self,
        command: C,
        services: &Services,
    ) -> impl Future<Output = Exit<C::Reply, C::Rejection>>;
}

/// The app answers the query `Q`, with the services a story provided. A
/// paged query answers the page `page` asks for, its `take` clamped to
/// the app's own page sizes ([`Take::clamp`](crate::query::Take::clamp)).
pub trait Asks<Q: Query>: App {
    /// Answer the query its input.
    fn ask(
        &mut self,
        input: Q::Input,
        page: &PageOptions,
        services: &Services,
    ) -> impl Future<Output = Exit<Q::Output, Q::Rejection>>;
}

/// The commands an app lists: a tuple of up to twelve, each of which it [`Sends`].
pub trait Commands<A: App>: sealed::Commands<A> {}

impl<A: App, T: sealed::Commands<A>> Commands<A> for T {}

/// The queries an app lists: a tuple of up to twelve, each of which it [`Asks`].
pub trait Queries<A: App>: sealed::Queries<A> {}

impl<A: App, T: sealed::Queries<A>> Queries<A> for T {}

/// How a story's command or query reaches the impl of the app that lists
/// it, and why no other crate lists one (the sealed-trait pattern).
pub(crate) mod sealed {
    use super::App;
    use crate::context::ContextKey;
    use crate::driver::DriverFuture;
    use crate::dynamic::{Key, Val};
    use crate::message::Exit;
    use crate::model::Services;
    use crate::query::PageOptions;

    pub trait Commands<A: App> {
        /// The request contexts the command named by `command` declares, if it is one of these.
        fn declares(command: &Key) -> Option<Vec<ContextKey>>;

        /// Send the command `value`, named by `command`, if it is one of these.
        fn send<'a>(
            app: &'a mut A,
            command: &Key,
            value: &Val,
            services: &'a Services,
        ) -> Option<DriverFuture<'a, Exit<Val, Val>>>;
    }

    pub trait Queries<A: App> {
        /// Ask the query named by `query` its `input`, if it is one of these.
        fn ask<'a>(
            app: &'a mut A,
            query: &Key,
            input: &Val,
            page: &'a PageOptions,
            services: &'a Services,
        ) -> Option<DriverFuture<'a, Exit<Val, Val>>>;
    }
}

/// How an operation ended, as the erased driver says it.
fn erased<T: Message, E: Message>(exit: Exit<T, E>) -> Exit<Val, Val> {
    match exit {
        Exit::Success(value) => Exit::Success(Val::new(value)),
        Exit::Failure(error) => Exit::Failure(Val::new(error)),
        Exit::Die(defect) => Exit::Die(defect),
    }
}

/// An operation that dies at once with a defect said so.
fn died<'a>(message: String) -> DriverFuture<'a, Exit<Val, Val>> {
    Box::pin(ready(Exit::Die(Defect::new(message))))
}

macro_rules! listed {
    ($($t:ident),*) => {
        impl<A: App $(+ Sends<$t>)* $(, $t: Command)*> sealed::Commands<A> for ($($t,)*) {
            fn declares(command: &Key) -> Option<Vec<ContextKey>> {
                $(
                    if command.is::<$t>() {
                        return Some(<$t::Context as Context>::declared());
                    }
                )*
                None
            }

            fn send<'a>(
                app: &'a mut A,
                command: &Key,
                value: &Val,
                services: &'a Services,
            ) -> Option<DriverFuture<'a, Exit<Val, Val>>> {
                $(
                    if command.is::<$t>() {
                        let Some(command) = value.downcast_ref::<$t>().cloned() else {
                            return Some(died(format!("{} was sent a {}", $t::NAME, value.tag())));
                        };
                        return Some(Box::pin(async move {
                            erased(Sends::<$t>::send(app, command, services).await)
                        }));
                    }
                )*
                None
            }
        }

        impl<A: App $(+ Asks<$t>)* $(, $t: Query)*> sealed::Queries<A> for ($($t,)*) {
            fn ask<'a>(
                app: &'a mut A,
                query: &Key,
                input: &Val,
                page: &'a PageOptions,
                services: &'a Services,
            ) -> Option<DriverFuture<'a, Exit<Val, Val>>> {
                $(
                    if query.is::<$t>() {
                        let Some(input) = input.downcast_ref::<$t::Input>().cloned() else {
                            return Some(died(format!(
                                "{} was asked with another input type",
                                $t::NAME
                            )));
                        };
                        return Some(Box::pin(async move {
                            erased(Asks::<$t>::ask(app, input, page, services).await)
                        }));
                    }
                )*
                None
            }
        }
    };
}

impl<A: App> sealed::Commands<A> for () {
    fn declares(_: &Key) -> Option<Vec<ContextKey>> {
        None
    }

    fn send<'a>(
        _: &'a mut A,
        _: &Key,
        _: &Val,
        _: &'a Services,
    ) -> Option<DriverFuture<'a, Exit<Val, Val>>> {
        None
    }
}

impl<A: App> sealed::Queries<A> for () {
    fn ask<'a>(
        _: &'a mut A,
        _: &Key,
        _: &Val,
        _: &'a PageOptions,
        _: &'a Services,
    ) -> Option<DriverFuture<'a, Exit<Val, Val>>> {
        None
    }
}

listed!(T1);
listed!(T1, T2);
listed!(T1, T2, T3);
listed!(T1, T2, T3, T4);
listed!(T1, T2, T3, T4, T5);
listed!(T1, T2, T3, T4, T5, T6);
listed!(T1, T2, T3, T4, T5, T6, T7);
listed!(T1, T2, T3, T4, T5, T6, T7, T8);
listed!(T1, T2, T3, T4, T5, T6, T7, T8, T9);
listed!(T1, T2, T3, T4, T5, T6, T7, T8, T9, T10);
listed!(T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11);
listed!(T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11, T12);

/// An [`App`] as a [`Driver`](super::Driver), with the configuration it starts each
/// run's app from: each session a fresh app, each command and query sent to
/// its impl. One the app does not list dies, naming it.
pub struct AppDriver<A: App> {
    config: A::Config,
}

impl<A: App> AppDriver<A> {
    /// The driver of the app `A`, which starts each run's app from `config`.
    #[must_use]
    pub fn new(config: A::Config) -> AppDriver<A> {
        AppDriver { config }
    }
}

impl<A: App<Config: Default>> Default for AppDriver<A> {
    fn default() -> AppDriver<A> {
        AppDriver::new(A::Config::default())
    }
}

impl<A: App<Config: Clone>> Clone for AppDriver<A> {
    fn clone(&self) -> AppDriver<A> {
        AppDriver::new(self.config.clone())
    }
}

impl<A: App<Config: fmt::Debug>> fmt::Debug for AppDriver<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppDriver")
            .field("app", &std::any::type_name::<A>())
            .field("config", &self.config)
            .finish()
    }
}

impl<A: App> Drives for AppDriver<A> {
    type Session = A;

    fn start(&self) -> DriverFuture<'_, Result<A, Defect>> {
        Box::pin(A::start(&self.config))
    }

    fn send<'a>(
        &'a self,
        app: &'a mut A,
        command: &'a Key,
        value: &'a Val,
        services: &'a Services,
    ) -> DriverFuture<'a, Exit<Val, Val>> {
        <A::Commands as sealed::Commands<A>>::send(app, command, value, services).unwrap_or_else(
            || died(format!("the app does not list the command {command} in its Commands")),
        )
    }

    /// What the command declares, or nothing for one the app does not
    /// list: sent, it dies.
    fn declares(&self, command: &Key) -> Option<Vec<ContextKey>> {
        Some(<A::Commands as sealed::Commands<A>>::declares(command).unwrap_or_default())
    }

    fn query<'a>(
        &'a self,
        app: &'a mut A,
        query: &'a Key,
        input: &'a Val,
        page: &'a PageOptions,
        services: &'a Services,
    ) -> DriverFuture<'a, Exit<Val, Val>> {
        <A::Queries as sealed::Queries<A>>::ask(app, query, input, page, services).unwrap_or_else(
            || died(format!("the app does not list the query {query} in its Queries")),
        )
    }

    fn set_clock<'a>(
        &'a self,
        app: &'a mut A,
        at: Timestamp,
    ) -> DriverFuture<'a, Result<(), Defect>> {
        Box::pin(App::set_clock(app, at))
    }

    fn advance<'a>(&'a self, app: &'a mut A, by: Duration) -> DriverFuture<'a, Result<(), Defect>> {
        Box::pin(App::advance(app, by))
    }
}
