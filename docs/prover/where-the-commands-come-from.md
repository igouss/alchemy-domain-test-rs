Up: [The prover](../the-prover.md)

## Where the commands come from

`Prove::new(A)` takes them from `A::Commands`, the type the model lowers too: `()`, one command, or a tuple of
up to six lists, nested for more. Two traits are implemented on that type: `CommandList<A>`, which the model
lowers through, and `prove::SymbolicCommands<A>`, which hands the prover each command with its `Symbolic` bound
(`EachSymbolicCommand::command::<C>`). Each has one impl for a single command (`impl<C: Command + Symbolic>
SymbolicCommands<A> for C`) and one per tuple, which do not conflict (E0119) because the crate owns `Command`, and
no tuple is one. A command that is not `Symbolic` makes `Prove::new(A)` fail to compile ("the
commands of `A` are not all `Symbolic`").

