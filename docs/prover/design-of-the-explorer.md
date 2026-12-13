Up: [Proving an aggregate's rules](../proving-rules.md)

## Design of the explorer

**Explorer** (`src/prove/prover/explore/`). A thread-local `Run` holds a z3 solver and the decisions taken. At a
symbolic comparison the backend builds the z3 condition and asks the explorer for a side: when both `path ∧ c`
and `path ∧ ¬c` are satisfiable it takes one and pushes the other onto a DFS stack; when only one is, it takes
that one; a solver `unknown` counts as reachable and makes the verdict `Unknown`. The function runs again from
the start for each prefix on the stack, and a re-run that reaches another decision is `Misread`: the code is not
deterministic.

**Shapes are decisions, not symbols.** An enum's variant, an `Option`'s presence, a `Vec`'s length (up to
`vec_bound`) and a `bool` are real Rust values chosen by `choose(n)`, so `match`, `if let`, iterators and
closures in domain code run unmodified. Only the leaves are symbols: `Int` a 64-bit bit-vector, `Str` a z3 string.

**Overflow is a branch.** The side on which an operator overflows panics ("Int addition overflowed"), the other
asserts no overflow. A concrete `Int` panics with the same message: `Int` is `i64` with overflow checks on, in
release too.

**Obligations** (`src/prove/prover/proving/`): one exploration per command, and one per (rule, command). Each
path makes a fresh clock, a fresh state (left out if an invariant refuses it), a fresh command with the id and
version it is sent under and its declared contexts; then runs `decide`, folds `evolve`, and runs the rule. What
those fresh values range over is `Proof::assumptions`, which the report prints. Two more things are assumed:
the commands are those the aggregate lists in `type Commands`, every one the model sends it; and a `Sealed<T>` is
sealed (any subject, any value), since the runtime seals what a command carries before `decide` sees it. A command
that leaves a plain one in the state fails "the state stays one its type allows", as the runtime would refuse to
store its event.

**Counterexamples are confirmed by running the real code concretely.** The model of a path is asked for small
values first; the same `Symbolic::fresh` runs again reading those values, so each choice replays; the real code
runs on them with no symbol involved. `Violated` or `Death` is reported only when the concrete run agrees.

**Not followed, never guessed.** Formatting a symbolic value, `Int::get`, `Str::as_str`, `String::from`,
`Timestamp::millis` or a symbolic value kept from another path panics with an `Unsupported` payload, and the
verdict is `NotTranslated`, at the domain's line where the operation has it (`#[track_caller]`). Formatting has no
line: the standard library calls `Debug` and `Display` and does not pass its caller on.

**Hashing is followed.** While a proof runs, every `Int` and `Str` hashes to one constant, so a `HashMap` keyed
by them puts every key in one bucket and tells keys apart by `==`, which branches symbolically: sound, as equal
values hash equally.

**The clock is symbolic.** A `Timestamp` holds an `Int` of milliseconds, and each path makes one fresh `now`, as
upstream's prover stamps a command (`Paths.ts` `stamp`). It is made first on the path, so its bounds are two
decisions an obligation takes once, not on every path. A counterexample shows that time, and its story starts with
`.clock("..")`, first, since a story's clock only moves forward.

### Limits

- A `Vec` in the state, a command or a context caps every rule of that aggregate at `Bounded`.
- A loop over a symbolic bound ends in `Unknown`.
- No path merging: every branch forks, so independent `if`s are exponential, up to `max_paths`. Multiplying two
  symbolic values is slow (see [Measured timings](measured-timings.md)).
- Of strings, only equality is followed.
- A `Timestamp` stops at year 9999, as `Timestamp::parse` does, so an aggregate that moves a stored time forward
  without bound (a lease only ever renewed) is never proved, where upstream's `DateTime` has no last year.
- The explorer ends a path by unwinding, so the crate needs `panic = "unwind"` (under `abort` it does not
  compile), and domain code that `catch_unwind`s around its own logic would swallow a path's end. `Verify`'s own
  catch, of a death a sequence reaches, is around a concrete sequence, never around a proof.
- Determinism is checked by the site and kind of each decision; nondeterminism in values is caught only when the
  concrete confirmation disagrees (`Unconfirmed`).
