//! The commands an aggregate lists, as types: `()`, one command, or tuples
//! of lists. A prover walks the symbolic ones.

use super::{Aggregate, Command, Handles};
use crate::context::SymbolicContext;
use crate::symbolic::Symbolic;

/// The commands an aggregate decides, as its [`Commands`](crate::aggregate::Aggregate::Commands)
/// type lists them: `()` for none, one command (`DepositMoney`), or a tuple
/// of up to six lists (`(OpenAccount, DepositMoney, WithdrawMoney)`), a list
/// of which may be a tuple itself, for more. The aggregate implements
/// [`Handles`] for each. Upstream's `Aggregate(name, { commands: [..] })`.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a list of commands `{A}` decides",
    note = "`type Commands` is `()`, one command, or a tuple of up to six lists (nest a tuple for more), and `{A}` implements `Handles<C>` for each command `C` in it"
)]
pub trait CommandList<A: Aggregate>: 'static {
    /// Hand each command to `visitor`, in the order listed.
    fn each<V: EachCommand<A>>(visitor: &mut V);
}

/// What a [`CommandList`] hands each of its commands to.
pub trait EachCommand<A: Aggregate> {
    /// Take `C`, the next command of the list, in the order listed: `A` decides it.
    fn command<C: Command>(&mut self)
    where
        A: Handles<C>;
}

/// A [`CommandList`] whose every command is [`Symbolic`]: the commands a
/// prover decides symbolically, all of them, as the aggregate lists them.
#[diagnostic::on_unimplemented(
    message = "the commands of `{A}` are not all `Symbolic`",
    note = "a proof decides every command in `{A}`'s `type Commands`, sent with any value of each request context it declares: derive `Symbolic` for each"
)]
pub trait SymbolicCommands<A: Aggregate>: CommandList<A> {
    /// Hand each command to `visitor`, in the order listed.
    fn each_symbolic<V: EachSymbolicCommand<A>>(visitor: &mut V);
}

/// What a [`SymbolicCommands`] hands each of its commands to.
pub trait EachSymbolicCommand<A: Aggregate> {
    /// Take `C`, the next command of the list, in the order listed: `A` decides it, and a
    /// prover can make it and each request context it declares symbolic.
    fn command<C: Command + Symbolic>(&mut self)
    where
        A: Handles<C>,
        C::Context: SymbolicContext;
}

impl<A: Aggregate> CommandList<A> for () {
    fn each<V: EachCommand<A>>(_: &mut V) {}
}

impl<A: Aggregate> SymbolicCommands<A> for () {
    fn each_symbolic<V: EachSymbolicCommand<A>>(_: &mut V) {}
}

/// One command is a list of itself. No tuple is a `Command`, so this and the
/// tuples' impls never overlap.
impl<A: Handles<C>, C: Command> CommandList<A> for C {
    fn each<V: EachCommand<A>>(visitor: &mut V) {
        visitor.command::<C>();
    }
}

impl<A: Handles<C>, C: Command + Symbolic> SymbolicCommands<A> for C
where
    C::Context: SymbolicContext,
{
    fn each_symbolic<V: EachSymbolicCommand<A>>(visitor: &mut V) {
        visitor.command::<C>();
    }
}

macro_rules! tuple_commands {
    ($($l:ident),+) => {
        impl<A: Aggregate, $($l: CommandList<A>),+> CommandList<A> for ($($l,)+) {
            fn each<V: EachCommand<A>>(visitor: &mut V) {
                $($l::each(visitor);)+
            }
        }

        impl<A: Aggregate, $($l: SymbolicCommands<A>),+> SymbolicCommands<A> for ($($l,)+) {
            fn each_symbolic<V: EachSymbolicCommand<A>>(visitor: &mut V) {
                $($l::each_symbolic(visitor);)+
            }
        }
    };
}

tuple_commands!(L1, L2);
tuple_commands!(L1, L2, L3);
tuple_commands!(L1, L2, L3, L4);
tuple_commands!(L1, L2, L3, L4, L5);
tuple_commands!(L1, L2, L3, L4, L5, L6);
