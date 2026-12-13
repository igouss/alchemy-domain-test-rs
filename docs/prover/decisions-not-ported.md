Up: [Proving an aggregate's rules](../proving-rules.md)

## Decisions (`src/decision.rs`): not ported

Upstream's `Prove.decision` (`decisionReport`, `Induction.decisionRow`) proves that a decision keeps every
rule of the aggregates it reads, and its own transitions. That prover is not ported: a feature this crate does
not have, not a compromise in what it has. A decision's command is checked by the search like any other, and
an aggregate a decision reads keeps its rules unproved (`Gap::Decision`). This section says what porting it
takes.

A decision reads several instances named by the command (a `Slot<Account>` per id its `reads` gives), and
records on each.

- **What blocks it.** Instance ids are `String`s built from the command's ids. In a proof those ids are symbolic
  `Str`s, and turning one into a `String` is not followed. Whether `from == to` (aliasing) is exactly what a
  proof must explore.
- **What it takes:**
  1. `Reads` keyed by `Str` ids, or `Reads` whose ids are shapes (`Reads` is sealed: the library's). For each pair of slots,
     `choose` whether they are the same instance, then give each distinct instance a fresh state that its
     aggregate's invariants allow.
  2. A public way to build `Slot`s from (aggregate, id, state) and to take back what was recorded on each.
     Today a `Reader` reads only from the runtime.
  3. Obligations per aggregate read: fold the recorded events with each aggregate's own `evolve`, then check its
     invariants and transitions. A decision's own transitions (upstream proves them) need a rule type over
     the reads before and after.
  4. `Verify`'s coverage check then counts a proved decision as covering the aggregates it reads.
     Today a decision that reads an aggregate keeps its rules unproved (`Gap::Decision`).

