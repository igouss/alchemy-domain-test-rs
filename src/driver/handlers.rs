//! A driver of handlers, as a [`DriverBuilder`](super::DriverBuilder)
//! builds it: each command and query it answers by its handler, erased.

use crate::dynamic::{Key, Name, Val};
use crate::message::{Defect, Exit, Message};
use crate::model::Services;
use crate::query::PageOptions;
use crate::time::Timestamp;
use std::collections::HashMap;
use std::future::ready;
use std::rc::Rc;
use std::time::Duration;

use super::{CommandRef, Driver, DriverFuture, QueryRef};

/// Starts a session.
pub(super) type Start<S> = Rc<dyn Fn() -> DriverFuture<'static, Result<S, Defect>>>;
/// Handles a command's value in a session.
pub(super) type HandleCommand<S> =
    Rc<dyn for<'a> Fn(&'a mut S, &'a Val, &'a Services) -> DriverFuture<'a, Exit<Val, Val>>>;
/// Answers a query's input in a session, for a page when it is paged.
pub(super) type AnswerQuery<S> = Rc<
    dyn for<'a> Fn(
        &'a mut S,
        &'a Val,
        &'a PageOptions,
        &'a Services,
    ) -> DriverFuture<'a, Exit<Val, Val>>,
>;
/// Sets a session's clock.
pub(super) type SetClock<S> =
    Rc<dyn for<'a> Fn(&'a mut S, Timestamp) -> DriverFuture<'a, Result<(), Defect>>>;
/// Moves a session's clock forward.
pub(super) type Advance<S> =
    Rc<dyn for<'a> Fn(&'a mut S, Duration) -> DriverFuture<'a, Result<(), Defect>>>;

/// A driver whose sessions are `S`s, each command and query handled by the
/// handler a [`DriverBuilder`](super::DriverBuilder) was given for it. A
/// command or a query it has no handler for dies, naming it. Cheap to clone.
pub struct HandlerDriver<S> {
    pub(super) start: Start<S>,
    pub(super) commands: HashMap<Key, (Name, HandleCommand<S>)>,
    pub(super) queries: HashMap<Key, (Name, AnswerQuery<S>)>,
    pub(super) clock: Option<SetClock<S>>,
    pub(super) advance: Option<Advance<S>>,
}

impl<S> Clone for HandlerDriver<S> {
    fn clone(&self) -> Self {
        HandlerDriver {
            start: self.start.clone(),
            commands: self.commands.clone(),
            queries: self.queries.clone(),
            clock: self.clock.clone(),
            advance: self.advance.clone(),
        }
    }
}

impl<S: 'static> Driver for HandlerDriver<S> {
    type Session = S;

    fn start(&self) -> DriverFuture<'_, Result<S, Defect>> {
        (self.start)()
    }

    fn send<'a>(
        &'a self,
        session: &'a mut S,
        command: &'a CommandRef,
        value: &'a Val,
        services: &'a Services,
    ) -> DriverFuture<'a, Exit<Val, Val>> {
        match self.commands.get(&command.key) {
            Some((_, handle)) => handle(session, value, services),
            None => died(format!(
                "the driver has no handler for the command {}",
                command.name
            )),
        }
    }

    fn query<'a>(
        &'a self,
        session: &'a mut S,
        query: &'a QueryRef,
        input: &'a Val,
        page: &'a PageOptions,
        services: &'a Services,
    ) -> DriverFuture<'a, Exit<Val, Val>> {
        match self.queries.get(&query.key) {
            Some((_, answer)) => answer(session, input, page, services),
            None => died(format!(
                "the driver has no handler for the query {}",
                query.name
            )),
        }
    }

    fn set_clock<'a>(
        &'a self,
        session: &'a mut S,
        at: Timestamp,
    ) -> DriverFuture<'a, Result<(), Defect>> {
        match &self.clock {
            Some(set) => set(session, at),
            None => Box::pin(ready(Err(Defect::new(
                "the driver has no handler that sets the clock",
            )))),
        }
    }

    fn advance<'a>(
        &'a self,
        session: &'a mut S,
        by: Duration,
    ) -> DriverFuture<'a, Result<(), Defect>> {
        match &self.advance {
            Some(advance) => advance(session, by),
            None => Box::pin(ready(Err(Defect::new(
                "the driver has no handler that moves the clock forward",
            )))),
        }
    }
}

/// An operation that dies at once with a defect said so.
fn died<'a>(message: String) -> DriverFuture<'a, Exit<Val, Val>> {
    Box::pin(ready(Exit::Die(Defect::new(message))))
}

/// A typed handler's exit, as the driver's caller holds it.
pub(super) fn erased<T: Message, E: Message>(exit: Exit<T, E>) -> Exit<Val, Val> {
    match exit {
        Exit::Success(value) => Exit::Success(Val::new(value)),
        Exit::Failure(error) => Exit::Failure(Val::new(error)),
        Exit::Die(defect) => Exit::Die(defect),
    }
}
