use crate::{Aggregate, Command, Message};

/// A command's [`Replying`](Command::Replying): [`NoReply`] for a reply of `()`, [`Replied`] for
/// any other, and nothing else, as no other crate names it.
pub trait Replying<R>: 'static {}

/// The [`Replying`](Command::Replying) of a command whose reply is `()`: nothing gives it.
#[derive(Debug)]
pub enum NoReply {}

/// The [`Replying`](Command::Replying) of a command with a reply: the block that decides it gives
/// it, an aggregate in [`Replies`], a decision in
/// [`DecisionReplies`](crate::decision::DecisionReplies).
#[derive(Debug)]
pub enum Replied {}

impl Replying<()> for NoReply {}
impl<R: Message> Replying<R> for Replied {}

/// A command that declares a reply, its [`Replying`](Command::Replying) [`Replied`]: what an
/// aggregate's [`Replies`] or a decision's [`DecisionReplies`](crate::decision::DecisionReplies)
/// gives. Every such command is one: there is nothing to implement.
#[diagnostic::on_unimplemented(
    message = "`{Self}` declares no reply: nothing gives it",
    note = "a command declares its reply in `#[command(reply = ..)]`"
)]
pub trait RepliedCommand: Command {}

#[diagnostic::do_not_recommend]
impl<C: Command> RepliedCommand for C where C: replied::IsReplied<C::Replying> {}

mod replied {
    use super::Replied;

    pub trait IsReplied<R> {}

    impl<C> IsReplied<Replied> for C {}
}

/// An aggregate's reply to a command it decides that declares one (`#[command(reply = ..)]`). A
/// command with no reply needs none.
///
/// # Examples
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use std::convert::Infallible;
/// # #[derive(Clone, Debug, PartialEq, Message)]
/// # pub enum CounterEvent { Added { by: i64 } }
/// # #[derive(Clone, Debug, Default, PartialEq, Message)]
/// # pub struct Total { pub total: i64 }
/// #[derive(Clone, Debug, PartialEq, Message, Command)]
/// #[command(reply = Total)]
/// pub struct Add { pub by: i64 }
///
/// #[derive(Debug, Block)]
/// pub struct Counter;
///
/// impl Aggregate for Counter {
///     type State = Total;
///     type Event = CounterEvent;
///     type Commands = Add;
///     fn evolve(counter: Total, CounterEvent::Added { by }: &CounterEvent, _: &Envelope<'_>) -> Total {
///         Total { total: counter.total + by }
///     }
/// }
///
/// impl Handles<Add> for Counter {
///     fn target(_: &Add) -> String { "c-1".into() }
///     fn decide(_: &Total, add: &Add, _: &Cx<'_>) -> Result<Vec<CounterEvent>, Infallible> {
///         Ok(vec![CounterEvent::Added { by: add.by }])
///     }
/// }
///
/// impl Replies<Add> for Counter {
///     fn reply(counter: &Total, _: &Add) -> Total { counter.clone() }
/// }
///
/// let model = Model::builder("Counting").aggregate(Counter).build()?;
/// Story::new()
///     .when(Add { by: 2 })
///     .replied(Total { total: 2 })
///     .check_on(&InMemory::new(model));
/// # Ok::<(), DefinitionError>(())
/// ```
pub trait Replies<C: RepliedCommand>: Aggregate {
    /// The reply, from the state after the events.
    fn reply(state: &Self::State, command: &C) -> C::Reply;
}

pub(crate) use given::GivesReply;

mod given {
    use super::{NoReply, Replied, RepliedCommand, Replies};
    use crate::{Aggregate, Command};

    /// How `A` gives `C`'s reply, as `C`'s `Replying` says: one impl per marker, so the two never
    /// overlap.
    pub trait ReplyOf<A: Aggregate, C: Command> {
        fn reply(state: &A::State, command: &C) -> C::Reply;
    }

    impl<A: Aggregate, C: Command<Reply = ()>> ReplyOf<A, C> for NoReply {
        fn reply(_: &A::State, _: &C) {}
    }

    impl<A: Replies<C>, C: RepliedCommand> ReplyOf<A, C> for Replied {
        fn reply(state: &A::State, command: &C) -> C::Reply {
            A::reply(state, command)
        }
    }

    #[diagnostic::on_unimplemented(
        message = "`{Self}` gives no reply to `{C}`",
        note = "`{C}` declares a reply: `{Self}` gives it in `impl Replies<{C}> for {Self}`"
    )]
    pub trait GivesReply<C: Command>: Aggregate {
        fn reply(state: &Self::State, command: &C) -> C::Reply;
    }

    impl<A: Aggregate, C: Command> GivesReply<C> for A
    where
        C::Replying: ReplyOf<A, C>,
    {
        fn reply(state: &A::State, command: &C) -> C::Reply {
            <C::Replying as ReplyOf<A, C>>::reply(state, command)
        }
    }
}
