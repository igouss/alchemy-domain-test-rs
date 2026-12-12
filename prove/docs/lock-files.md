Up: [prove/README.md](../README.md)

## Lock files

Upstream keeps each rule's source text, and asks the solver about a rule whose text changed. Rust cannot run old
source again, so a rule is kept as **what it means** (`src/meaning.rs`):

- **Reading a rule.** The rule runs over a fresh state (a transition over a fresh step: `before` and `after`,
  and the command and each request context made as the rule reads them: whether the command is of a type it
  asks for, the aggregate lists, then any one of it; a context absent, or any value). Each **shape** is the list
  of choices that built what the rule read: variants, presences, lengths, the command's type. Per shape, the
  meaning is the disjunction of the conditions of the paths on which the rule returns `true`. It is written as
  SMT-LIB2, with the variables it reads (`var int state.level`). Variables are named after the value's path, so
  the text is stable while the rule and the types are (`command.to`, `cx.Operator.admin`). A rule the prover
  cannot read (it formats a symbolic value, reads the events a step recorded, or a command the aggregate does not
  list) is a `Meaning::Unread` with the reason. The lock keeps it by name only, and the report
  lists it.
- **Comparing.** For a rule whose meaning changed, the current rules run the same way. For each path on which all
  invariants hold now (a transition: the invariants on both states, and the transition), the locked formula of
  that shape is loaded with `Solver::load_smtlib2`, and z3 is asked for values that make it false. A model is a
  state the rules allow now and the locked rule refused. It is built concretely, and the real rules are run on
  it, before it is reported `Weaker`. This is upstream's `compare`.
  - A shape the lock does not have, or a variable the state no longer has, is `Unknown`.
- **The file.** `Verify::lock` writes and reads it (`src/verify/lock.rs` in the library): plain lines per model
  and rule, no serde.
  - Unchanged: passes.
  - A rewrite that says as much or more: passes, and is relocked.
  - Weaker: fails, with the state.
  - A rule taken out: fails.
  - A new rule: added.
  - A rule no prover reads (a model's rule, or an aggregate's without a prover): kept by name.
  - `UPDATE_VERIFY_LOCK=1` relocks everything and reports what was let go. `CI` never writes, and fails on a rule
    the file lacks. `lock_mode` overrides the environment.
- Tests in `tests/lock.rs` cover: unchanged, a rewrite that means the same, stronger, weaker (invariant and
  transition), update, a rule taken out, CI, a corrupt file, a rule kept by name that gains its meaning, and a
  transition over the command and its sender made weaker.

