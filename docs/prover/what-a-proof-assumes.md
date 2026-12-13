Up: [Proving an aggregate's rules](../proving-rules.md)

## What a proof assumes (`Proof::assumptions`)

- **The clock is any time from 1970 to 2100, one per command.** `decide`'s `cx.now()` and every event's
  `envelope.at()` are that one time. It is not ordered after the times the state holds: a state the invariants
  allow may hold a later time, as upstream's may. A rule that needs the clock past such a time is violated.
- **Times are years 0000 to 9999.** A `Timestamp` in a command or context is any time `Timestamp::parse`
  reads. One in a state is too, and each command is proved to keep it so ("the state stays one its type
  allows"): a command that moves it past year 9999 is reported, and no rule is proved while one may.
- **The command is sent under any id, to the instance at any version.** `decide`'s `cx.command_id()` is any
  string and its `cx.version()` any version from 0, as upstream's prover has them; a counterexample says which
  (`sent as:`).
- **The envelope is fixed, but for its time.** Each event's envelope is `Aggregate/proof` with its number on the
  stream from 1 and command id `proof`, committed at the clock's time: `evolve` does not see the id `decide`
  saw.
- **Contexts.** A command is sent with any value of each request context it declares (its `type Context`, as
  upstream's command middleware `provides` it), and a transition reads the one `decide` was given. One the
  command does not declare is absent: `decide` cannot read it, and a transition's `get::<T>()` is `None`.
  `Verify` sends each command with the values it is given of what it declares, and the proof reads the same
  declaration, so the two cannot disagree.
- **Commands.** The commands are the ones the aggregate lists in `type Commands`: every one the model sends
  to it.
- **Sealed values are sealed.** A `Sealed<T>` in a state, a command or a context is any subject (a `Str`) and any
  value of `T`, sealed: the runtime seals what a command carries before `decide` sees it, and never stores an
  event that holds a plain one. A command that leaves a plain one in the state fails "the state stays one its
  type allows", as the runtime would refuse to store its event (`Unsealed`). Upstream's prover takes a sealed
  value's `{subject, box}` as two strings; nothing in the domain reads the box, here or there.

