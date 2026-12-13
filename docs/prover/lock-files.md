Up: [Proving an aggregate's rules](../proving-rules.md)

## Lock files

Upstream keeps each rule's source text, and asks the solver about a rule whose text changed. Every rule is kept as it
is written here too (`rule!` keeps its text). Rust cannot run old source again, so a rule a prover reads is kept as
**what it means** too (`src/prove/prover/meaning/`), under `means`:

- **Reading a rule.** The rule runs over a fresh state (a transition over a fresh step: `before` and `after`,
  and the command and each request context made as the rule reads them: whether the command is of a type it
  asks for, the aggregate lists, then any one of it; a context any value when the command declares it, absent when
  it does not). Each **shape** is the list
  of choices that built what the rule read: variants, presences, lengths, the command's type. Per shape, the
  meaning is the disjunction of the conditions of the paths on which the rule returns `true`. It is written as
  SMT-LIB2, with the variables it reads (`var int state.level`); shapes that mean the same are written once,
  under each of their keys (`shape 0 1`). Variables are named after the value's path, so
  the text is stable while the rule and the types are (`command.to`, `cx.Operator.admin`).
- **The events.** A rule that reads `step.events()` reads what `decide` records for the step's command from
  `before`: the command it read, or else any one of a type the aggregate lists (a choice among them), handled at
  any time, sent under any id and version, with the step's contexts (any value of each one its command declares, as
  `decide` may read any). A step `decide` rejects, records nothing on, or dies on holds no rule to it, and is
  left out. The formula then holds `decide`'s conditions too (`command.to`, `now`, `version`), so a change to
  `decide` alone can make the rule compare `Weaker` (it lets through events it did not record before) or
  `Unknown` (a shape or variable that is gone). `after` stays its own fresh state.
- **Kept as written only.** A rule the prover cannot read has no meaning, only the reason: it does something
  the prover does not follow (formats a symbolic value, say), reads a command the aggregate does not list
  or the events of one (a decision's, or any, for an aggregate that lists none), or has more paths than the
  limits allow. The lock keeps it as it is written only, and the report lists it under "Locked as written only".
- **Comparing.** For a rule whose meaning changed, the current rules run the same way. For each path on which all
  invariants hold now (a transition: the invariants on both states, and the transition), the locked formula of
  that shape is loaded with `Solver::load_smtlib2`, and z3 is asked for values that make it false. A model is a
  state the rules allow now and the locked rule refused. It is built concretely, and the real rules are run on
  it, before it is reported `Weaker`. This is upstream's `compare`.
  - A shape the lock does not have, or a variable the state no longer has, is `Unknown`.
- **The file.** `Verify::lock` writes and reads it (`src/verify/lock/`): plain lines per model
  and rule, no serde.
  - Unchanged: passes; so does a text a formatter changed.
  - A rewrite that says as much or more: passes, and is relocked as it is written now.
  - Weaker: fails, with the state.
  - A rule taken out: fails.
  - A new rule: added.
  - A rule no prover reads (a model's own, a decision's, an aggregate's without a prover, or one the prover cannot
    read): kept as it is written only; one whose text changed, but for what a formatter changes, fails, as
    upstream's does with every rule but an aggregate's invariant. One whose text is the same, which a prover reads
    now, gains its meaning; one whose text changed fails, as nothing read what it meant.
  - `UPDATE_VERIFY_LOCK=1` relocks everything and reports what was let go. `CI` never writes, and fails on a rule
    the file lacks. `lock_mode` overrides the environment.
- Tests in `tests/lock/` cover: unchanged, a rewrite that means the same, stronger, weaker (invariant and
  transition), update, a rule taken out, CI, a corrupt file (`main.rs`); and what a lock reads (`reads.rs`): a rule
  kept as written that gains its meaning, one kept as written whose text changed, a transition over the command and
  its sender made weaker, a transition over the events made weaker, and one over the events of an aggregate that
  lists no commands, locked as written only.

