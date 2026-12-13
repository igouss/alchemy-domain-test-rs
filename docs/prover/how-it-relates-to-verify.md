Up: [Proving an aggregate's rules](../proving-rules.md)

## How it relates to Verify

`Verify` runs the proofs it is given first, then searches as always. A proof alone does not make a rule
`Proved`: the search must not break it, and the proof must cover the model as `Verify` runs it. A decision that
reads the aggregate may record on it unproved, and a command the model's aggregate lists that a prover leaves out
is decided by nothing the proof saw; either keeps the rule unproved, with the `Gap` that says which.

Each confirmed counterexample feeds the search: its command, at its time (`act(command).at(now)`), joins the
commands the search sends, which moves its clock there first unless it is already past it. A violation from a
reachable state so becomes an ordinary broken rule with its story, one broken only at later times included. The
search starts at 2026-01-01 and its clock only moves forward, so a rule broken only at earlier times stays not
proved, shown with the counterexample's `.clock(..)` (`tests/rules/clock.rs`).

A counterexample's values are their `Debug` text, since one report holds every aggregate's values; the command
`Verify` sends is the value itself. A death a proof finds keeps the rules by default, as upstream's `Induction.ts`
takes a handler that dies; a death a sequence of the search reaches always fails, as a real-code failure fails
upstream's (`Explore.undone`).
