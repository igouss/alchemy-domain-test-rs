Up: [Proving an aggregate's rules](../proving-rules.md)

## Design of the explorer

**Explorer** (`src/prove/prover/explore/`). A thread-local `Run` holds a z3 solver and the decisions taken. At a symbolic
comparison, the backend builds the z3 condition and asks the explorer for a side. The explorer asks z3 whether
`path ∧ c` and `path ∧ ¬c` are satisfiable:

- If both are, it takes one side and pushes "decisions so far + the other side" onto a DFS stack.
- If only one is, it takes that side without forking.
- A solver `unknown` counts as reachable and makes the verdict `Unknown`.

The function runs again from the start for each prefix on the stack. A re-run that reaches a different decision
(another site or kind) is `Misread`: the code is not deterministic.

**Shapes are decisions, not symbols.** `choose(n)` is a decision with no condition. The following are real Rust
values, so `match`, `if let`, iterators and closures in domain code run unmodified:

- an enum's variant
- an `Option`'s presence
- a `Vec`'s length, up to `vec_bound`
- a `bool`

Only the leaves are symbols: `Int` is a 64-bit bit-vector, and `Str` is a z3 string.

**Overflow is a branch.** The side on which `+ - * / %` or unary minus overflows panics ("Int addition
overflowed"). The other side asserts no overflow. A concrete `Int` uses `checked_*` and panics with the same
message: `Int` is `i64` with overflow checks on, in release too.

**Obligations** (`src/prove/prover/proving/`). There is one exploration per command, plus one per (rule, command). On each
path:

1. Build a fresh clock, `now` (see "The clock is symbolic").
2. Build a fresh state, and leave the path out if an invariant refuses it.
3. Build a fresh command, the id it is sent under and its instance's version (any id, any version from 0), and
   the declared contexts.
4. `decide` with `Cx::new(now, command_id, &services).at_version(version)`.
5. Fold `evolve` with a proof envelope committed at `now`.
6. Run the rule.

`accepted` is true when some path records an event. `dies` is a path that panics in `decide` or `evolve`.

**Counterexamples are confirmed by running the real code concretely.**

- The model of a path is asked for small values first.
- The same `Symbolic::fresh` runs again in model mode, so each variable reads its model value and each choice
  replays.
- The real code then runs on those values with no symbol involved.
- `Violated` or `Death` is reported only when the concrete run agrees, and `Unconfirmed` when it does not.

**Not followed, never guessed.** The following panic with an `Unsupported` payload, and the verdict is
`NotTranslated`, with the domain's line where the operation knows its caller (`#[track_caller]`):

- `Debug` or `Display` of a symbolic value (no line: the standard library calls them and does not pass its
  caller on)
- `Int::get` or `Str::as_str` on one, or `String::from` of one, or `Timestamp::millis` or `to_iso` of a symbolic
  time (with the line)
- a symbolic value kept from another path

**Hashing is followed.** While a proof runs, every `Int` and `Str` hashes to one constant, symbolic or not, so
a `HashMap` or `HashSet` keyed by them puts every key in one bucket and tells keys apart by `==`, which
branches symbolically. That is sound: equal values hash equally. Outside a proof they hash by value.

**The clock is symbolic.** A `Timestamp` holds an `Int` of milliseconds. Each path makes one fresh time, `now`,
as upstream's prover stamps a command (`Paths.ts` `stamp`): `decide` reads it as `cx.now()`, and `evolve` as
every event's `envelope.at()`. It is any time from 1970-01-01 to 2100-01-01, upstream's bounds, and it is not
ordered after the times the state holds. It is made first on the path, so its bounds are two decisions an
obligation takes once (two paths, left out), not on every path. A rule over code that compares times is proved
for every time, or violated at a time. The counterexample shows that time (`now`), and its story steps start with
`.clock("..")`: first, so a history put under it runs at that time too, since a
story's clock only moves forward. A `Timestamp` in a state, command or context is any time `Timestamp::parse`
reads (years 0000 to 9999), so one a counterexample prints parses back, and adding a `Duration` to it overflows
only for a duration of some 290 million years.

The crate needs `panic = "unwind"`: the explorer ends a path by unwinding out of the domain's code. Under
`panic = "abort"` it does not compile (`compile_error!`).

