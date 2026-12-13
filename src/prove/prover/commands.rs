//! The commands an aggregate lists, as a prover walks them: each one symbolic.

use crate::aggregate::{Aggregate, Command, CommandList, Handles};
use crate::context::SymbolicContext;
use crate::symbolic::Symbolic;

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

impl<A: Aggregate> SymbolicCommands<A> for () {
    fn each_symbolic<V: EachSymbolicCommand<A>>(_: &mut V) {}
}

impl<A: Handles<C>, C: Command + Symbolic> SymbolicCommands<A> for C
where
    C::Context: SymbolicContext,
{
    fn each_symbolic<V: EachSymbolicCommand<A>>(visitor: &mut V) {
        visitor.command::<C>();
    }
}

macro_rules! tuple_symbolic_commands {
    ($($l:ident),+) => {
        impl<A: Aggregate, $($l: SymbolicCommands<A>),+> SymbolicCommands<A> for ($($l,)+) {
            fn each_symbolic<V: EachSymbolicCommand<A>>(visitor: &mut V) {
                $($l::each_symbolic(visitor);)+
            }
        }
    };
}

tuple_symbolic_commands!(L1, L2);
tuple_symbolic_commands!(L1, L2, L3);
tuple_symbolic_commands!(L1, L2, L3, L4);
tuple_symbolic_commands!(L1, L2, L3, L4, L5);
tuple_symbolic_commands!(L1, L2, L3, L4, L5, L6);
