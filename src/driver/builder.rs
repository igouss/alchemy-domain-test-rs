//! Declaring a driver from typed handlers: each command and query the
//! system answers, by its handler, and how a session is made.

use crate::aggregate::Command;
use crate::dynamic::Val;
use crate::message::{Defect, Exit, Message};
use crate::model::Services;
use crate::query::{PageOptions, PageRequest, PagedQuery, Query, Take};
use crate::time::Timestamp;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::future::ready;
use std::rc::Rc;
use std::time::Duration;

use super::handlers::{Advance, AnswerQuery, HandleCommand, HandlerDriver, SetClock, Start};
use super::{CommandRef, DriverError, DriverFuture, DriverProblem, QueryRef};

/// A driver being declared, whose sessions are `S`s: a handler per command
/// and per query, and how the clock is set, if it is. `build` checks the
/// declaration. Each handler is given the session, the command or the
/// query's input as its own type, and the services the spec provided; it
/// answers an [`Exit`] of the command's or the query's own types. Each
/// has a sync form (`command`), and an async one (`command_async`,
/// given an `async` closure) for a handler that does real I/O.
///
/// See [the module](super) for an example.
#[must_use = "a driver is declared for nothing until it is built: end it with .build()"]
#[derive(Debug)]
pub struct DriverBuilder<S> {
    driver: HandlerDriver<S>,
    problems: Vec<DriverProblem>,
}

impl<S: 'static> DriverBuilder<S> {
    /// A driver whose every session is made by `make`: `DriverBuilder::new(Store::default)`.
    pub fn new(make: impl Fn() -> S + 'static) -> DriverBuilder<S> {
        DriverBuilder::starting(Rc::new(move || Box::pin(ready(Ok(make())))))
    }

    /// A driver whose every session is made by `make`, which may do real
    /// I/O (create a database schema, start a server) and may fail: a spec
    /// whose session cannot start fails with the defect, before any step.
    pub fn new_async(make: impl AsyncFn() -> Result<S, Defect> + 'static) -> DriverBuilder<S> {
        let make = Rc::new(make);
        DriverBuilder::starting(Rc::new(move || {
            let make = make.clone();
            Box::pin(async move { make().await })
        }))
    }

    fn starting(start: Start<S>) -> DriverBuilder<S> {
        DriverBuilder {
            driver: HandlerDriver {
                start,
                commands: HashMap::new(),
                queries: HashMap::new(),
                clock: None,
                advance: None,
            },
            problems: Vec::new(),
        }
    }

    /// Handle the command `C`.
    pub fn command<C: Command>(
        self,
        handle: impl Fn(&mut S, C, &Services) -> Exit<C::Reply, C::Rejection> + 'static,
    ) -> DriverBuilder<S> {
        self.handling(
            CommandRef::of::<C>(),
            command_handler(move |session, value, services| {
                Box::pin(ready(match command_of::<C>(value) {
                    Ok(command) => handle(session, command, services).erased(),
                    Err(defect) => Exit::Die(defect),
                }))
            }),
        )
    }

    /// Handle the command `C` with an `async` closure.
    pub fn command_async<C: Command>(
        self,
        handle: impl AsyncFn(&mut S, C, &Services) -> Exit<C::Reply, C::Rejection> + 'static,
    ) -> DriverBuilder<S> {
        let handle = Rc::new(handle);
        self.handling(
            CommandRef::of::<C>(),
            command_handler(move |session, value, services| {
                let handle = handle.clone();
                let command = command_of::<C>(value);
                Box::pin(async move {
                    match command {
                        Ok(command) => handle(session, command, services).await.erased(),
                        Err(defect) => Exit::Die(defect),
                    }
                })
            }),
        )
    }

    /// Answer the query `Q`, which answers one result.
    pub fn query<Q: Query>(
        self,
        answer: impl Fn(&mut S, Q::Input, &Services) -> Exit<Q::Output, Q::Rejection> + 'static,
    ) -> DriverBuilder<S> {
        self.answering(
            QueryRef::of::<Q>(),
            query_handler(move |session, input, _, services| {
                Box::pin(ready(match input_of::<Q>(input) {
                    Ok(input) => answer(session, input, services).erased(),
                    Err(defect) => Exit::Die(defect),
                }))
            }),
        )
    }

    /// Answer the query `Q`, which answers one result, with an `async` closure.
    pub fn query_async<Q: Query>(
        self,
        answer: impl AsyncFn(&mut S, Q::Input, &Services) -> Exit<Q::Output, Q::Rejection> + 'static,
    ) -> DriverBuilder<S> {
        let answer = Rc::new(answer);
        self.answering(
            QueryRef::of::<Q>(),
            query_handler(move |session, input, _, services| {
                let answer = answer.clone();
                let input = input_of::<Q>(input);
                Box::pin(async move {
                    match input {
                        Ok(input) => answer(session, input, services).await.erased(),
                        Err(defect) => Exit::Die(defect),
                    }
                })
            }),
        )
    }

    /// Answer the paged query `Q` a page at a time, with these page sizes
    /// ([`Take::DEFAULT`] for upstream's): the handler is given the page
    /// asked for, its `take` already clamped to them, as a model's
    /// [`AnswersPages`](crate::query::AnswersPages) is.
    pub fn paged_query<Q: PagedQuery>(
        self,
        take: Take,
        answer: impl Fn(&mut S, Q::Input, &PageRequest, &Services) -> Exit<Q::Output, Q::Rejection>
        + 'static,
    ) -> DriverBuilder<S> {
        self.answering(
            QueryRef::of::<Q>(),
            query_handler(move |session, input, page, services| {
                let request = clamped(take, page);
                Box::pin(ready(match input_of::<Q>(input) {
                    Ok(input) => answer(session, input, &request, services).erased(),
                    Err(defect) => Exit::Die(defect),
                }))
            }),
        )
    }

    /// Answer the paged query `Q` a page at a time with an `async`
    /// closure: see [`paged_query`](Self::paged_query).
    pub fn paged_query_async<Q: PagedQuery>(
        self,
        take: Take,
        answer: impl AsyncFn(&mut S, Q::Input, &PageRequest, &Services) -> Exit<Q::Output, Q::Rejection>
        + 'static,
    ) -> DriverBuilder<S> {
        let answer = Rc::new(answer);
        self.answering(
            QueryRef::of::<Q>(),
            query_handler(move |session, input, page, services| {
                let answer = answer.clone();
                let request = clamped(take, page);
                let input = input_of::<Q>(input);
                Box::pin(async move {
                    match input {
                        Ok(input) => answer(session, input, &request, services).await.erased(),
                        Err(defect) => Exit::Die(defect),
                    }
                })
            }),
        )
    }

    /// Set the system's clock, as a spec's `clock` step does. Without it
    /// the driver controls no clock: the step fails.
    pub fn clock(
        self,
        set: impl Fn(&mut S, Timestamp) -> Result<(), Defect> + 'static,
    ) -> DriverBuilder<S> {
        self.setting_clock(clock_handler(move |session, at| {
            Box::pin(ready(set(session, at)))
        }))
    }

    /// Set the system's clock with an `async` closure: see [`clock`](Self::clock).
    pub fn clock_async(
        self,
        set: impl AsyncFn(&mut S, Timestamp) -> Result<(), Defect> + 'static,
    ) -> DriverBuilder<S> {
        let set = Rc::new(set);
        self.setting_clock(clock_handler(move |session, at| {
            let set = set.clone();
            Box::pin(async move { set(session, at).await })
        }))
    }

    /// Move the system's clock forward, as a spec's `advance` step does.
    /// Without it the driver controls no clock: the step fails.
    pub fn advance(
        self,
        advance: impl Fn(&mut S, Duration) -> Result<(), Defect> + 'static,
    ) -> DriverBuilder<S> {
        self.advancing(advance_handler(move |session, by| {
            Box::pin(ready(advance(session, by)))
        }))
    }

    /// Move the system's clock forward with an `async` closure: see
    /// [`advance`](Self::advance).
    pub fn advance_async(
        self,
        advance: impl AsyncFn(&mut S, Duration) -> Result<(), Defect> + 'static,
    ) -> DriverBuilder<S> {
        let advance = Rc::new(advance);
        self.advancing(advance_handler(move |session, by| {
            let advance = advance.clone();
            Box::pin(async move { advance(session, by).await })
        }))
    }

    /// The driver.
    ///
    /// # Errors
    /// Every problem of its declaration: a command or a query with two
    /// handlers, two clocks.
    pub fn build(self) -> Result<HandlerDriver<S>, DriverError> {
        if self.problems.is_empty() {
            Ok(self.driver)
        } else {
            Err(DriverError {
                problems: self.problems,
            })
        }
    }

    fn handling(mut self, command: CommandRef, handle: HandleCommand<S>) -> DriverBuilder<S> {
        match self.driver.commands.entry(command.key) {
            Entry::Occupied(_) => self.problems.push(DriverProblem::TwoCommandHandlers {
                command: command.name,
            }),
            Entry::Vacant(vacant) => {
                vacant.insert((command.name, handle));
            }
        }
        self
    }

    fn answering(mut self, query: QueryRef, answer: AnswerQuery<S>) -> DriverBuilder<S> {
        match self.driver.queries.entry(query.key) {
            Entry::Occupied(_) => self
                .problems
                .push(DriverProblem::TwoQueryHandlers { query: query.name }),
            Entry::Vacant(vacant) => {
                vacant.insert((query.name, answer));
            }
        }
        self
    }

    fn setting_clock(mut self, set: SetClock<S>) -> DriverBuilder<S> {
        if self.driver.clock.is_some() {
            self.problems.push(DriverProblem::TwoClocks);
        } else {
            self.driver.clock = Some(set);
        }
        self
    }

    fn advancing(mut self, advance: Advance<S>) -> DriverBuilder<S> {
        if self.driver.advance.is_some() {
            self.problems.push(DriverProblem::TwoAdvances);
        } else {
            self.driver.advance = Some(advance);
        }
        self
    }
}

/// The page a paged handler is given: the one asked for, its `take`
/// clamped to the handler's page sizes.
fn clamped(take: Take, page: &PageOptions) -> PageRequest {
    PageRequest {
        after: page.after.clone(),
        take: take.clamp(page.take),
    }
}

/// The command a handler of `C` is sent, as `C`'s.
fn command_of<C: Command>(value: &Val) -> Result<C, Defect> {
    value_of(value, || format!("{} was sent a {}", C::NAME, value.tag()))
}

/// The input a handler of `Q` is asked, as `Q`'s.
fn input_of<Q: Query>(input: &Val) -> Result<Q::Input, Defect> {
    value_of(input, || {
        format!("{} was asked with another input type", Q::NAME)
    })
}

fn value_of<T: Message>(value: &Val, why: impl Fn() -> String) -> Result<T, Defect> {
    value
        .downcast_ref::<T>()
        .cloned()
        .ok_or_else(|| Defect::new(why()))
}

// Each erased handler, its closure's lifetimes tied as the handler's type
// says: the future may borrow what it is given.

fn command_handler<S, F>(handle: F) -> HandleCommand<S>
where
    F: for<'a> Fn(&'a mut S, &'a Val, &'a Services) -> DriverFuture<'a, Exit<Val, Val>> + 'static,
{
    Rc::new(handle)
}

fn query_handler<S, F>(answer: F) -> AnswerQuery<S>
where
    F: for<'a> Fn(
            &'a mut S,
            &'a Val,
            &'a PageOptions,
            &'a Services,
        ) -> DriverFuture<'a, Exit<Val, Val>>
        + 'static,
{
    Rc::new(answer)
}

fn clock_handler<S, F>(set: F) -> SetClock<S>
where
    F: for<'a> Fn(&'a mut S, Timestamp) -> DriverFuture<'a, Result<(), Defect>> + 'static,
{
    Rc::new(set)
}

fn advance_handler<S, F>(advance: F) -> Advance<S>
where
    F: for<'a> Fn(&'a mut S, Duration) -> DriverFuture<'a, Result<(), Defect>> + 'static,
{
    Rc::new(advance)
}
