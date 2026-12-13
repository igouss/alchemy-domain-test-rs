Up: [Proving an aggregate's rules](../proving-rules.md)

## Where the commands come from

`Prove::new(A)` takes them from `A::Commands`, the type the model lowers too: `()`, one command, or a tuple of
up to six lists, nested for more. Each must be `Symbolic`: a command that is not makes `Prove::new(A)` fail to
compile ("the commands of `A` are not all `Symbolic`").

