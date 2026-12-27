//! Commands, and what deciding one answers. The model keeps one decider per command type, and
//! the runtime sends a command to it.

use super::list::{CommandList, EachCommand};
use super::reply::{GivesReply, Replying};
use crate::Block;
use crate::block::StreamRef;
use crate::context::{Context, sent_without};
use crate::dynamic::{CommandSpec, Fault, Val};
use crate::message::typed;
use crate::runtime::Decided;
use crate::{Aggregate, Cx, Defect};
use crate::{Exit, Message};
use std::any::TypeId;

/// Declares a [`Command`](trait@Command) named by its tag (the struct's
/// name, or the tag `#[message(tag = "..")]` gives), so its name (its
/// [`Block`]) and its tag are one; its context, rejection and reply as `#[command(..)]` says,
/// each `()`, [`Infallible`](std::convert::Infallible) and `()` unless it says. A command with
/// a reply has it given by the block that decides it ([`Replies`](crate::Replies), or
/// [`DecisionReplies`](crate::decision::DecisionReplies)); one with none needs nothing.
///
/// # Examples
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::{CurrentActor, NotOwner};
/// #[derive(Clone, Debug, PartialEq, Message, Command)]
/// #[command(context = CurrentActor, rejection = NotOwner, reply = i64)]
/// struct Withdraw {
///     amount: i64,
/// }
///
/// #[derive(Clone, Debug, PartialEq, Message, Command)]
/// #[message(tag = "CloseAccount")]
/// struct Close;
///
/// assert_eq!((Withdraw::NAME, Close::NAME), ("Withdraw", "CloseAccount"));
/// ```
///
/// The attribute declares nothing else (its name is its tag):
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// #[derive(Clone, Debug, PartialEq, Message, Command)]
/// #[command(name = "Shut")]
/// struct Close;
/// ```
///
/// and declares each once:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// #[derive(Clone, Debug, PartialEq, Message, Command)]
/// #[command(reply = i64, reply = u64)]
/// struct Close;
/// ```
///
/// A context, a rejection or a reply it does not have is left out, not
/// written as its default (`context = ()`, `rejection = Infallible` or
/// `reply = ()` is refused):
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// #[derive(Clone, Debug, PartialEq, Message, Command)]
/// #[command(context = ())]
/// struct Close;
/// ```
///
/// A command is a struct: an enum's tag is each variant's.
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// #[derive(Clone, Debug, PartialEq, Message, Command)]
/// enum Close {
///     Now,
///     Later,
/// }
/// ```
#[cfg(feature = "derive")]
pub use alchemy_domain_derive::Command;

/// A request to change something. The model sends it to the one block that
/// decides it: the aggregate that lists it in its
/// [`Commands`](crate::Aggregate::Commands), or the decision whose command it is.
///
/// Every value it carries to be sealed ([`Sealed::plain`](crate::vault::Sealed::plain)),
/// in whichever field, is sealed as it arrives (and as it is scheduled),
/// before it is decided or stored: the runtime hands it to
/// [`Message::seal`], which `#[derive(Message)]` writes.
///
/// [`#[derive(Command)]`](derive@crate::Command#examples) declares it from
/// what differs from the defaults; an impl by hand says every item, and its
/// name in an `impl Block`.
pub trait Command: Message + Block {
    /// Every way the command is refused: an enum, or [`Infallible`](std::convert::Infallible).
    type Rejection: Message;
    /// What the sender gets back: `()` for nothing.
    type Reply: Message;
    /// Who gives the reply: [`NoReply`](crate::aggregate::NoReply) for a reply of `()`, which
    /// nothing gives; [`Replied`](crate::aggregate::Replied) for any other, which the block that
    /// decides the command gives.
    type Replying: Replying<Self::Reply>;
    /// The request contexts it is sent with (what upstream's command
    /// middleware `provides`): `()` for none, one [`RequestContext`], or a
    /// tuple of them. `decide` reads them with [`Cx::context`]; it is sent
    /// without one only to die before it is decided.
    ///
    /// [`RequestContext`]: crate::RequestContext
    type Context: Context;
}

/// A command that declares no [`RequestContext`](crate::RequestContext) (`Context = ()`), so it
/// can fire later on the clock without a caller. Every such command implements this
/// automatically.
#[diagnostic::on_unimplemented(
    message = "`{Self}` declares a request context, so it cannot be scheduled without a caller",
    label = "scheduled timers fire on the clock without a caller request context",
    note = "declare a scheduled command without `#[command(context = ..)]`, or on a `Host` pass a `Caller` to `Host::schedule_with`"
)]
pub trait SchedulableCommand: Command {}

#[diagnostic::do_not_recommend]
impl<C: Command> SchedulableCommand for C where C: uncontextual::NoContext<C::Context> {}

mod uncontextual {
    pub trait NoContext<X> {}

    impl<C> NoContext<()> for C {}
}

/// An aggregate's decision of one command. The aggregate lists the command
/// in its [`Commands`](crate::Aggregate::Commands) for the model to send it
/// here, as in [the crate's example](crate#examples). A command with a reply
/// has it given in [`Replies`](crate::Replies) too.
pub trait Handles<C: Command>: Aggregate + GivesReply<C> {
    /// The id of the instance the command is for: upstream's `targetOf`.
    fn target(command: &C) -> String;

    /// Pure: it reads the state, the command, the clock and what the command's middleware provided.
    ///
    /// # Errors
    /// The rejection the command is refused with.
    fn decide(
        state: &Self::State,
        command: &C,
        cx: &Cx<'_, C::Context>,
    ) -> Result<Vec<Self::Event>, C::Rejection>;
}

/// What an accepted command returns: upstream's receipt. See [the host's
/// example](crate::host#examples).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Receipt<R> {
    /// What the command answered, from the state after its events.
    pub reply: R,
    /// Each stream the command was decided on, with how many events it holds
    /// now: its instance's, or each instance its decision read (in the order
    /// the decision committed them), whether or not it recorded there.
    pub commits: Vec<Commit>,
    /// The events it committed, in the order they were recorded: none for
    /// an accepted command that records nothing. A command sent again under
    /// its id answers them as they are now: a rewrite since changed them, or
    /// removed some. A decision's are those of every instance it recorded
    /// on; [`events_of`](Self::events_of) gives one aggregate's, typed.
    pub(crate) events: Vec<Val>,
}

impl<R> Receipt<R> {
    /// The events it committed that are `A`'s, in order.
    #[must_use]
    pub fn events_of<A: Aggregate>(&self, _: A) -> Vec<A::Event> {
        self.events.iter().filter_map(|event| event.downcast_ref::<A::Event>().cloned()).collect()
    }
}

/// A command sent under an id of its caller's that an earlier, different
/// command was sent under (upstream's `CommandIdReused`): the id names
/// the command first sent with it, so this one is not applied. See [the
/// host's example](crate::host#examples) of an id sent again.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct CommandIdReused {
    /// The id reused: the caller's, first sent with another command.
    pub command_id: String,
}

impl crate::Message for CommandIdReused {
    fn tag(&self) -> &'static str {
        "CommandIdReused"
    }
    fn seal(&mut self, _: &mut crate::vault::Seal) {}
    fn unsealed(&self) -> Option<&str> {
        None
    }
}

impl std::fmt::Display for CommandIdReused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "CommandIdReused: the command id {} was sent before with another command",
            self.command_id
        )
    }
}

impl std::error::Error for CommandIdReused {}

/// Why a command sent under an id of its caller's was not accepted: its
/// rejection, or the id was sent before with another command (upstream's
/// `send` with a `commandId` fails with either): what
/// [`Effects::send_as`](crate::Effects::send_as) fails with.
///
/// # Examples
///
/// A saga step that pays a bonus under an id its run's key names, so a run
/// that reaches the step again pays nothing twice; another command already
/// sent under the id is a bug, which the run dies of:
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::DefinitionError;
/// # use bank_domain::{Account, AccountEvent, Balance, Cents, CurrentActor, DepositMoney, DepositRejection};
/// use alchemy_domain_test::aggregate::{CommandIdReused, Refused};
/// use alchemy_domain_test::saga::{Executes, Saga, SagaExpected, SagaStatus};
///
/// #[derive(Debug, Saga)]
/// #[saga(input = Cents, rejection = DepositRejection)]
/// struct WelcomeBonus;
///
/// impl Executes<WelcomeBonus> for WelcomeBonus {
///     async fn run(&self, cx: Effects, account_id: String, bonus: Cents) -> Result<(), DepositRejection> {
///         let cx = cx.with(CurrentActor::System("welcome".into()));
///         let deposit = DepositMoney { account_id: account_id.as_str().into(), amount: bonus };
///         match cx.send_as(format!("welcome:{account_id}"), deposit).await {
///             Ok(_) => Ok(()),
///             Err(Refused::Rejected(rejection)) => Err(rejection),
///             Err(Refused::CommandIdReused(CommandIdReused { command_id, .. })) => {
///                 cx.defect(format!("{command_id} names another command")).await
///             }
///         }
///     }
/// }
///
/// #[story]
/// fn main() -> Result<(), DefinitionError> {
///     let bank = Model::builder("Bank").aggregate(Account).saga(WelcomeBonus, |_| WelcomeBonus).build()?;
///     let (sams, kims) = (Account::at("a-1"), Account::at("a-2"));
///     Story::new()
///         .given(&sams, [AccountEvent::AccountOpened { customer_id: "sam", owner: "sam", tax_id: "tax-sam" }])
///         .given(&kims, [AccountEvent::AccountOpened { customer_id: "kim", owner: "kim", tax_id: "tax-kim" }])
///         .start(WelcomeBonus, "a-1", Cents::new(500))
///         .then(&sams, [AccountEvent::MoneyDeposited { amount: 500, balance_after: 500 }])
///         .saga(WelcomeBonus, "a-1", SagaStatus::Completed(()))
///         // The bonus sent again under its id is answered its first receipt, and paid no more.
///         .provide(CurrentActor::System("welcome"))
///         .when_as("welcome:a-1", DepositMoney { account_id: "a-1", amount: 500 })
///         .replied(Balance { balance: 500 })
///         .then_nothing(&sams)
///         // Another deposit took Kim's id first: the run dies of the reuse.
///         .when_as("welcome:a-2", DepositMoney { account_id: "a-2", amount: 20 })
///         .then(&kims, [AccountEvent::MoneyDeposited { amount: 20, balance_after: 20 }])
///         .start(WelcomeBonus, "a-2", Cents::new(500))
///         .saga(WelcomeBonus, "a-2", SagaExpected::Died)
///         .check_on(&InMemory::new(bank));
///     Ok(())
/// }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused<R> {
    /// The command was decided, and refused with this rejection.
    Rejected(R),
    /// The id was sent before with another command.
    CommandIdReused(CommandIdReused),
}

impl<R: std::fmt::Debug> std::fmt::Display for Refused<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::Rejected(rejection) => write!(f, "rejected with {rejection:?}"),
            Refused::CommandIdReused(reused) => reused.fmt(f),
        }
    }
}

impl<R: std::fmt::Debug> std::error::Error for Refused<R> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Refused::CommandIdReused(reused) => Some(reused),
            Refused::Rejected(_) => None,
        }
    }
}

/// One stream a command was decided on, and its version after it, in a
/// [`Receipt`]. See [the host's example](crate::host#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Commit {
    /// The stream decided on: the command's instance's, or one its decision read.
    pub stream: StreamRef,
    /// How many events the stream ever recorded, its own included.
    pub version: u64,
}

/// Each command `A` lists, lowered, in the order listed.
pub(crate) fn command_specs<A: Aggregate>() -> Vec<CommandSpec> {
    struct Lowering(Vec<CommandSpec>);
    impl<A: Aggregate> EachCommand<A> for Lowering {
        fn command<C: Command>(&mut self)
        where
            A: Handles<C>,
        {
            self.0.push(command_spec::<A, C>());
        }
    }
    let mut lowering = Lowering(Vec::new());
    A::Commands::each(&mut lowering);
    lowering.0
}

fn command_spec<A: Handles<C>, C: Command>() -> CommandSpec {
    let spec = CommandSpec::new(
        C::NAME,
        |command: &Val| Ok(A::target(typed::<C>(command, "a command")?)),
        |state: &Val, command: &Val, cx: &Cx<'_>| {
            let state = typed::<A::State>(state, "a state")?;
            let cx = cx
                .declaring::<C::Context>()
                .map_err(|missing| Fault::new(sent_without(C::NAME, &missing).to_string()))?;
            Ok(match A::decide(state, typed::<C>(command, "a command")?, &cx) {
                Ok(events) => Exit::Success(events.into_iter().map(Val::new).collect()),
                Err(rejection) => Exit::Failure(Val::new(rejection)),
            })
        },
        |state: &Val, _: &[Val], command: &Val| {
            let state = typed::<A::State>(state, "a state")?;
            Ok(Val::new(<A as GivesReply<C>>::reply(state, typed::<C>(command, "a command")?)))
        },
    );
    CommandSpec { ty: Some(TypeId::of::<C>()), ..spec.context(C::Context::declared()) }
}

pub(crate) fn typed_receipt<C: Command>(raw: Receipt<Val>) -> Result<Receipt<C::Reply>, Defect> {
    let reply = typed::<C::Reply>(&raw.reply, "a reply").map_err(|fault| fault.defect())?.clone();
    Ok(Receipt { reply, commits: raw.commits, events: raw.events })
}

/// What `C` was decided as, as `C`'s: its receipt, or its rejection; or
/// why a host's reply or rejection is not of `C`'s types, as the defect it is.
pub(crate) fn receipt<C: Command>(
    decided: Decided,
) -> Result<Result<Receipt<C::Reply>, C::Rejection>, Defect> {
    Ok(match decided {
        Ok(raw) => Ok(typed_receipt::<C>(raw)?),
        Err(rejection) => Err(typed::<C::Rejection>(&rejection, "a rejection")
            .map_err(|fault| fault.defect())?
            .clone()),
    })
}
