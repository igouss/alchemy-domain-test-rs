use crate::Story;
use crate::aggregate::{CommandIdReused, Ref};
use crate::context::CarriesFor;
use crate::dynamic::Val;
use crate::story::{IntoExpected, Sending, Sent, StreamId, WhiteBox};
use crate::{Aggregate, Command};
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
///
/// See [`Story`'s example](crate::Story#examples).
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
        instance: impl std::borrow::Borrow<Ref<A>>,
        events: impl IntoIterator<Item = A::Event>,
    ) -> Story<WhiteBox, L, X> {
        let events = events.into_iter().map(Val::new).collect();
        self.then_do(|steps| steps.given_on(StreamId::of(instance.borrow()), events))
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
    /// and list them beside other events in a tuple.
    pub fn then<A: Aggregate>(
        self,
        instance: impl std::borrow::Borrow<Ref<A>>,
        events: impl IntoExpected<A::Event>,
    ) -> Story<WhiteBox, L, X> {
        let events = events
            .into_expected()
            .into_iter()
            .map(|expected| expected.map(&mut Val::new))
            .collect();
        self.then_do(|steps| steps.then_on(StreamId::of(instance.borrow()), events))
    }

    /// Nothing new was committed on a stream.
    pub fn then_nothing<A: Aggregate>(
        self,
        instance: impl std::borrow::Borrow<Ref<A>>,
    ) -> Story<WhiteBox, L, X> {
        self.then_do(|steps| steps.then_on(StreamId::of(instance.borrow()), Vec::new()))
    }

    /// Clear the typestate left by [`when`](Self::when) or [`when_as`](Self::when_as)
    /// so stories can be reassigned in loops. Pending rejection expectations
    /// (`query_rejected`, `read_rejected`, `peek_rejected`) cannot be settled:
    ///
    /// ```compile_fail,E0277
    /// # use alchemy_domain_test::prelude::*;
    /// # use bank_domain::*;
    /// #[story]
    /// fn main() {
    ///     let _ = Story::new()
    ///         .provide(CurrentActor::Customer("sam"))
    ///         .query_rejected(AccountTotal, ForAccount { account: "a-1" })
    ///         .settled();
    /// }
    /// ```
    pub fn settled(self) -> Story<R, (), X>
    where
        L: crate::story::sealed::SettledStep,
    {
        self.then_do(|steps| steps)
    }

    /// Apply `step` once for each item in `items`, settling the typestate after
    /// each iteration so repetitive setup or assertions compose fluently.
    pub fn each<I, R2, L2>(
        self,
        items: I,
        mut step: impl FnMut(Story<R, (), X>, I::Item) -> Story<R2, L2, X>,
    ) -> Story<R2, (), X>
    where
        R: crate::story::sealed::IntoReach<R2>,
        L: crate::story::sealed::SettledStep,
        L2: crate::story::sealed::SettledStep,
        I: IntoIterator,
    {
        let (mut steps, mut carried) = (self.steps, self.carried);
        for item in items {
            let next = step(Story { steps, carried, reach: std::marker::PhantomData }, item);
            steps = next.steps;
            carried = next.carried;
        }
        Story { steps: R::widen(steps), carried, reach: std::marker::PhantomData }
    }
}

impl Sent<'_> {
    /// The command itself, when it is a `C`.
    #[must_use]
    pub fn payload<C: Command>(&self) -> Option<&C> {
        self.payload.downcast_ref()
    }
}
