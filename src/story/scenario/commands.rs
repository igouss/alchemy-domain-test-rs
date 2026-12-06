//! A story's steps about commands: `given` history, `when`, `then`,
//! `rejected` and `replied`.

use crate::aggregate::{Aggregate, Command, CommandIdReused, Ref};
use crate::dynamic::Val;
use crate::story::{Expected, Sending, Sent, StreamId};
use std::marker::PhantomData;

use super::Scenario;

/// The type of a [`Scenario`] (or a [`Spec`](crate::spec::Spec)) whose last
/// `when` sent a `C`: `rejected` and `replied` take only what that
/// command declares.
#[derive(Debug)]
pub struct After<C>(PhantomData<C>);

impl<C: Command> Scenario<After<C>> {
    /// The last command was rejected with exactly this rejection.
    pub fn rejected(self, rejection: C::Rejection) -> Self {
        self.then_do(|steps| steps.rejected(Val::new(rejection)))
    }

    /// The last command's reply.
    pub fn replied(self, reply: C::Reply) -> Self {
        self.then_do(|steps| steps.replied(Val::new(reply)))
    }

    /// The last command was not applied: it was sent under `command_id`,
    /// which another command was sent under before (upstream's
    /// `rejected(new CommandIdReused({ commandId }))`).
    pub fn reused(self, command_id: impl Into<String>) -> Self {
        let reused = CommandIdReused {
            command_id: command_id.into(),
        };
        self.then_do(|steps| steps.rejected(Val::new(reused)))
    }
}

impl<Last> Scenario<Last> {
    /// History: events already committed on a stream. They reach views, but
    /// never trigger policies.
    pub fn given<A: Aggregate>(
        self,
        instance: &Ref<A>,
        events: impl IntoIterator<Item = A::Event>,
    ) -> Self {
        let events = events.into_iter().map(Val::new).collect();
        self.then_do(|steps| steps.given_on(StreamId::of(instance), events))
    }

    /// Send a command, then run every policy and saga until the model settles.
    pub fn when<C: Command>(self, command: C) -> Scenario<After<C>> {
        self.then_do(|steps| steps.sending(Sending::of(command), None))
    }

    /// [`when`](Self::when), under an id of the story's (upstream's
    /// `when(command, { commandId })`; a command the story does not name an
    /// id for is sent under `story:<step>`). Sent again under it, the
    /// command is answered its first receipt and decided no more, so nothing
    /// it caused runs again; another command under it is not applied:
    /// assert it with [`reused`](Scenario::reused).
    pub fn when_as<C: Command>(
        self,
        command_id: impl Into<String>,
        command: C,
    ) -> Scenario<After<C>> {
        let command_id = Some(command_id.into());
        self.then_do(|steps| steps.sending(Sending::of(command), command_id))
    }

    /// The next events committed on a stream, since the last `then` or
    /// `given` on it. Events listed one after another must commit in that
    /// order; wrap events whose order the model does not define in [`any_order`](crate::story::any_order).
    pub fn then<A, I>(self, instance: &Ref<A>, events: I) -> Self
    where
        A: Aggregate,
        I: IntoIterator,
        I::Item: Into<Expected<A::Event>>,
    {
        let events = events
            .into_iter()
            .map(|expected| expected.into().map(&Val::new))
            .collect();
        self.then_do(|steps| steps.then_on(StreamId::of(instance), events))
    }

    /// Nothing new was committed on a stream.
    pub fn then_nothing<A: Aggregate>(self, instance: &Ref<A>) -> Self {
        self.then_do(|steps| steps.then_on(StreamId::of(instance), Vec::new()))
    }
}

impl Sent<'_> {
    /// The command itself, when it is a `C`.
    #[must_use]
    pub fn payload<C: Command>(&self) -> Option<&C> {
        self.payload.downcast_ref()
    }

    /// The command, as the runtime holds it.
    #[must_use]
    pub fn value(&self) -> &Val {
        self.payload
    }
}
