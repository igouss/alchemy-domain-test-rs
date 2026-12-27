use crate::{Aggregate, Command, Handles};

/// The commands an aggregate decides, as its [`Commands`](crate::Aggregate::Commands)
/// type lists them: `()` for none, one command (`DepositMoney`), or a tuple
/// of up to twelve lists (`(OpenAccount, DepositMoney, WithdrawMoney)`), a list
/// of which may be a tuple itself, for more. The aggregate implements
/// [`Handles`] for each. Upstream's `Aggregate(name, { commands: [..] })`.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a list of commands `{A}` decides",
    note = "`type Commands` is `()`, one command, or a tuple of up to twelve lists (nest a tuple for more), and `{A}` implements `Handles<C>` for each command `C` in it"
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

impl<A: Aggregate> CommandList<A> for () {
    fn each<V: EachCommand<A>>(_: &mut V) {}
}

/// One command is a list of itself. No tuple is a `Command`, so this and the
/// tuples' impls never overlap.
impl<A: Handles<C>, C: Command> CommandList<A> for C {
    fn each<V: EachCommand<A>>(visitor: &mut V) {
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
    };
}

tuple_commands!(L1, L2);
tuple_commands!(L1, L2, L3);
tuple_commands!(L1, L2, L3, L4);
tuple_commands!(L1, L2, L3, L4, L5);
tuple_commands!(L1, L2, L3, L4, L5, L6);
tuple_commands!(L1, L2, L3, L4, L5, L6, L7);
tuple_commands!(L1, L2, L3, L4, L5, L6, L7, L8);
tuple_commands!(L1, L2, L3, L4, L5, L6, L7, L8, L9);
tuple_commands!(L1, L2, L3, L4, L5, L6, L7, L8, L9, L10);
tuple_commands!(L1, L2, L3, L4, L5, L6, L7, L8, L9, L10, L11);
tuple_commands!(L1, L2, L3, L4, L5, L6, L7, L8, L9, L10, L11, L12);
