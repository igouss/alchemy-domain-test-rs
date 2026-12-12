//! A story's steps about commands: `given` history, `when`, `then`,
//! `rejected` and `replied`.

use crate::aggregate::{Aggregate, Command, CommandIdReused, Ref};
use crate::context::CarriesFor;
use crate::dynamic::Val;
use crate::story::{IntoExpected, Sending, Sent, Story, StreamId, WhiteBox};
use std::marker::PhantomData;

/// The type of a [`Story`] whose last `when` sent a `C`: `rejected` and
/// `replied` take only what that command declares.
///
/// ```compile_fail,E0308
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::*;
/// #[story]
/// fn main() {
///     Story::new()
///         .when(DepositMoney { account_id: "a-1", amount: 100 })
///         .rejected(WithdrawRejection::NotOwner); // a deposit rejects with a DepositRejection
/// }
/// ```
#[derive(Debug)]
pub struct After<C>(PhantomData<C>);

impl<C: Command, R, X> Story<R, After<C>, X> {
    /// The last command was rejected with exactly this rejection.
    pub fn rejected(self, rejection: C::Rejection) -> Story<R, (), X> {
        self.then_do(|steps| steps.rejected(Val::new(rejection)))
    }

    /// The last command was accepted with exactly this reply.
    pub fn replied(self, reply: C::Reply) -> Story<R, (), X> {
        self.then_do(|steps| steps.replied(Val::new(reply)))
    }

    /// The last command was not applied: it was sent under `command_id`,
    /// which another command was sent under before (upstream's
    /// `rejected(new CommandIdReused({ commandId }))`).
    pub fn reused(self, command_id: impl Into<String>) -> Story<WhiteBox, (), X> {
        let reused = CommandIdReused { command_id: command_id.into() };
        self.then_do(|steps| steps.rejected(Val::new(reused)))
    }
}

impl<R, L, X> Story<R, L, X> {
    /// History: events already committed on a stream. They reach views, but
    /// never trigger policies.
    pub fn given<A: Aggregate>(
        self,
        instance: &Ref<A>,
        events: impl IntoIterator<Item = A::Event>,
    ) -> Story<WhiteBox, L, X> {
        let events = events.into_iter().map(Val::new).collect();
        self.then_do(|steps| steps.given_on(StreamId::of(instance), events))
    }

    /// Send a command, then let everything it sets off run (in memory,
    /// every policy and saga until the model settles). Its reply or its
    /// rejection is for the next steps to assert: one rejected must be
    /// asserted by the next step, or the story fails; one that dies fails
    /// the story here.
    pub fn when<C: Command>(self, command: C) -> Story<R, After<C>, X>
    where
        X: CarriesFor<C::Context, C>,
    {
        let carried = Some(self.carried_by::<C>());
        self.then_do(|steps| steps.sending(Sending::of(command), None, carried))
    }

    /// [`when`](Self::when), under an id of the story's (upstream's
    /// `when(command, { commandId })`; a command the story does not name an
    /// id for is sent under `story:<step>`). Sent again under it, the
    /// command is answered its first receipt and decided no more, so nothing
    /// it caused runs again; another command under it is not applied:
    /// assert it with [`reused`](Story::reused).
    pub fn when_as<C: Command>(
        self,
        command_id: impl Into<String>,
        command: C,
    ) -> Story<WhiteBox, After<C>, X>
    where
        X: CarriesFor<C::Context, C>,
    {
        let (command_id, carried) = (Some(command_id.into()), Some(self.carried_by::<C>()));
        self.then_do(|steps| steps.sending(Sending::of(command), command_id, carried))
    }

    /// The next events committed on a stream, since the last `then` or
    /// `given` on it. Events listed one after another must commit in that
    /// order; wrap events whose order the model does not define in [`any_order`](crate::story::any_order),
    /// and list them beside other events in a tuple (see [`IntoExpected`]).
    pub fn then<A: Aggregate>(
        self,
        instance: &Ref<A>,
        events: impl IntoExpected<A::Event>,
    ) -> Story<WhiteBox, L, X> {
        let events =
            events.into_expected().into_iter().map(|expected| expected.map(&Val::new)).collect();
        self.then_do(|steps| steps.then_on(StreamId::of(instance), events))
    }

    /// Nothing new was committed on a stream.
    pub fn then_nothing<A: Aggregate>(self, instance: &Ref<A>) -> Story<WhiteBox, L, X> {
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
    #[cfg(feature = "wasm")]
    pub(crate) fn value(&self) -> &Val {
        self.payload
    }
}
