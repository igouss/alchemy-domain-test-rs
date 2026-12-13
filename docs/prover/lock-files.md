Up: [Proving an aggregate's rules](../proving-rules.md)

## Lock files

Upstream keeps each rule's source text, and asks the solver about a rule whose text changed. Every rule is kept as
written here too (`rule!` keeps its text), but Rust cannot run old source again, so a rule a prover reads is also
kept as **what it means** (`src/prove/prover/meaning/`):

- **Reading a rule.** The rule runs over a fresh state (a transition over a fresh step: `before`, `after`, and
  the command and contexts as the rule reads them). Each **shape** is the list of choices that built what the rule
  read: variants, presences, lengths, the command's type. Per shape, the meaning is the disjunction of the
  conditions of the paths on which the rule returns `true`, written as SMT-LIB2 over variables named by the
  value's path (`command.to`, `cx.Operator.admin`), so the text is stable while the rule and the types are.
- **The events.** A rule that reads `step.events()` reads what `decide` records for the step's command, so its
  formula holds `decide`'s conditions too, and a change to `decide` alone can make the rule compare `Weaker` (it
  lets through events it did not record before).
- **Comparing.** For a rule whose meaning changed, the current rules run the same way, and on each path where the
  invariants hold now, z3 is asked for values that make the locked formula of that shape false. Such a model is a
  state the rules allow now and the locked rule refused; it is built concretely, and the real rules run on it,
  before it is reported `Weaker`. This is upstream's `compare`. A shape or variable the lock does not know is
  `Unknown`.
- **Kept as written only.** A rule the prover cannot read (a model's own, a decision's, one over a command its
  aggregate does not list, one with more paths than the limits allow) has no meaning. Its text is compared, as
  upstream compares every rule but an aggregate's invariant, and the report lists it under "Locked as written only".

The file is plain lines per model and rule (`src/verify/lock/`), no serde.
