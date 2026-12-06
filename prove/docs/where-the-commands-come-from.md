Up: [prove/README.md](../README.md)

## Where the commands come from

`Prove::<A>::new()` takes them from `A::Commands`, the type the model lowers too: `()`, one command, or a tuple of
up to six lists, nested for more. The library implements both traits on that type: `CommandList<A>`, which the
model lowers through, and `SymbolicCommands<A>`, which hands this crate each command with its `Symbolic` bound
(`EachSymbolicCommand::command::<C>`). This crate cannot implement a list trait of its own on the same types: one
impl for a single command (`impl<C: Command + Symbolic> Own<A> for C`) and one for tuples conflict here (E0119,
"upstream crates may add a new impl of trait `Command` for type `(_, _)`"), while in the library, which owns
`Command`, no tuple is one. A command that is not `Symbolic` makes `Prove::<A>::new()` fail to compile ("the
commands of `A` are not all `Symbolic`").

