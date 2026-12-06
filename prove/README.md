# alchemy-domain-prove

Proves an aggregate's rules by **running the real `decide`, `evolve` and rule code symbolically**, with z3. It
runs the library's own traits: `Aggregate`, `Handles`, `Invariant`, `Transition`, `Cx` and `Envelope`. It
does not read source. Domain code is ordinary Rust over `alchemy_domain_test::symbolic::Int` and `Str`. In a story, a test
or production these hold concrete values. In a proof they hold z3 terms.

```text
cargo test -j4 -p alchemy-domain-prove                  # every test below; about 17 s, 9 s of it the Cart test
cargo test -j4 -p alchemy-domain-prove -- --nocapture   # the same, printing every proof
PROVE_TRACE=1 …                                         # every decision and solver question, on stderr
```

## Crate layout, and why

| crate | holds | depends on |
| --- | --- | --- |
| `alchemy-domain-test` | `symbolic`: `Int`, `Str`, `Symbolic`, `choose`, `assume`, the `backend` seam; `verify`: `Verify` with `require_proved` and `lock`, and `verify::prover`: `Prover` and the proof reports | nothing (feature `derive`: the derive crate) |
| `alchemy-domain-derive` | `#[derive(Symbolic)]`, tokens read by hand | nothing |
| `alchemy-domain-prove` | the explorer, the z3 backend, `Prove<A>` (a `Prover`), `Limits`, `Unsupported`, rule meanings for locks. It re-exports nothing of the library's: a proof's types are imported from `alchemy_domain_test::verify::prover`, the values from its prelude or `symbolic` | the library, `z3 =0.25.0` (`gh-release`) |

**The values live in the library, the solver does not.**

- A domain crate names `Int`, `Str` and `Symbolic` without z3. In a story they are concrete and never leave the
  library.
- An operation with a symbolic operand goes through `backend::Backend`, a trait the prover implements and installs
  on its thread while it runs domain code. Without one, no symbolic value can exist.
- The other option was keeping everything in `prove/`, which would make z3 a dependency of every domain crate.
- The other option was a third, dependency-free `values` crate:
  - The orphan rule needs `impl Symbolic for Redacted<T>` in the crate that defines one of the two.
  - Domain crates already depend on the library for `Aggregate`.
  - A third crate would add a dependency to the library and buy nothing.

The seam is public and documented, not hidden: `backend::{Backend, Handle, Known, Arith, Compare}`, and
`Int::from_handle`/`known` (the same for `Str`). It is what a prover implements. Domain code never needs it.

**Proof reports live in the library too** (`Proof`, `Verdict`, `Counterexample`, `Death`, …). There is one
verdict type: the prover produces it, and `Verify` reads it.

The library keeps zero dependencies by default. z3 is a dependency of `alchemy-domain-prove` only. Its z3-sys
build script **downloads a prebuilt Z3 from GitHub** at build time, so a clean build needs network access. `prove`
is a workspace member, so `cargo … --workspace` builds z3. A plain `cargo test` at the root does not.

## Using it

```rust
#[derive(Clone, Debug, Default, PartialEq, Symbolic)]
pub struct AccountState { pub owner: Option<Str>, pub balance: Int, pub flagged: bool }

#[derive(Clone, Debug, PartialEq, Symbolic)]
pub struct FlagAccount {
    pub account_id: Str,
    #[symbolic(range = 0..=255)]          // a narrow integer: a u8 upstream
    pub risk: Int,
}

// type Commands = (OpenAccount, DepositMoney, WithdrawMoney, FlagAccount); in `impl Aggregate for Account`
let proof: Proof = Prove::<Account>::new()  // every command Account lists, each `Symbolic`
    .context::<CurrentActor>()             // cx.get::<CurrentActor>(): absent, or any value
    .run();

// or, as upstream's Verify does it:
Verify::new(&story).commands([..]).prove(Prove::<Account>::new()..).require_proved([RuleId::new("Account", "NeverOverdrawn")]).lock("verify.lock").check();
```

`#[derive(Symbolic)]` covers the following, and the `#[symbolic(..)]` field attributes add to it:

- named, tuple and unit structs
- enums, where every variant is explored
- generics, which get `T: Symbolic` added, and `where` clauses
- raw identifiers and doc comments

| attribute | effect |
| --- | --- |
| `#[symbolic(range = a..=b)]` | keeps an `Int` in its range, through `assume`; `allowed` checks it, and each command is proved to keep it (`Proof::fits`) |
| `#[symbolic(default)]` | the field is `Default::default()`, not varied; for a field a proof need not vary (`allowed` checks it is the default) |

The library implements `Symbolic` for:

- `Int` and `Str`
- `Timestamp`: any time from year 0000 to 9999
- `bool` and `()`
- `Option`, `Box` and `Redacted`
- `Vec`, up to `vec_bound` items
- 2- and 3-tuples
- `Never`, which has no value, so a path that needs one is left out

What a report looks like (`tests/account_proof.rs`, on the example bank's `Account`):

```text
Account (881.56ms)
  ✓ OpenAccount: 22 paths, accepted (29.42ms)
  ✗ DepositMoney: 40 paths, accepted (67.59ms)
    dies: attempt to add with overflow
      state:   AccountState { owner: None, balance: 9223372036854767616, flagged: false }
      command: DepositMoney { account_id: "", amount: 8193 }
      context: CurrentActor absent
      now:     1997-08-28T17:19:39.010Z
      sent as: "" at version 0
  ✗ WithdrawMoney: 44 paths, accepted (93.29ms)
    dies: attempt to subtract with overflow
      …
  ✓ FlagAccount: 30 paths, accepted (35.38ms)
  the state stays one its type allows
    ✓ OpenAccount: proved (22 paths, 24.46ms)
    ✓ DepositMoney: proved (40 paths, 62.62ms)
    ✓ WithdrawMoney: proved (44 paths, 82.17ms)
    ✓ FlagAccount: proved (30 paths, 34.74ms)
  invariant NeverOverdrawn
    ✓ OpenAccount: proved (22 paths, 26.68ms)
    ✗ DepositMoney: violated (4 paths, 10.76ms)
        state:   AccountState { owner: None, balance: 5, flagged: false }
        command: DepositMoney { account_id: "", amount: -26 }
        context: CurrentActor absent
        now:     1970-01-01T00:00:00.038Z
        sent as: "" at version 37
        events:  [MoneyDeposited { amount: -26, balance_after: -21 }]
        after:   AccountState { owner: None, balance: -21, flagged: false }
    ✓ WithdrawMoney: proved (44 paths, 170.96ms)
    ✓ FlagAccount: proved (30 paths, 39.87ms)
  transition AFlaggedAccountStaysFlagged
    ✓ OpenAccount: proved (22 paths, 24.41ms)
    …
```

The same aggregate in `Verify` (`tests/verify/account.rs`):

- `AFlaggedAccountStaysFlagged` is `Proved`.
- The deposit the proof found is sent by the search, and breaks `NeverOverdrawn` from a new account. A story shows
  it:

```text
Account.NeverOverdrawn (invariant) is broken: Account/ is AccountState { owner: None, balance: -26, flagged: false }
  The sequence that breaks it, as a story:
    story.scenario()
        .when(DepositMoney { account_id: "", amount: -26 })

  ✗ Account.NeverOverdrawn (invariant): broken, looked at 65 times
  ✓ Account.AFlaggedAccountStaysFlagged (transition): proved, looked at 65 times
  ! Account.DepositMoney dies: attempt to add with overflow, on DepositMoney { account_id: "", amount: 8193 } from AccountState { owner: None, balance: 9223372036854767616, flagged: false }, a state the rules allow
      story.scenario()
          .clock(Timestamp::parse("1997-08-28T17:19:39.010Z").unwrap())
          // from AccountState { owner: None, balance: 9223372036854767616, flagged: false }, a state the rules allow
          .when(DepositMoney { account_id: "", amount: 8193 })  // dies: attempt to add with overflow
  ! Account.WithdrawMoney dies: attempt to subtract with overflow, on WithdrawMoney { account_id: "", amount: -2305843009213693968 } from AccountState { owner: None, balance: 6917529027641082115, flagged: false }, a state the rules allow
      …
  35 sequences run
```

A rule broken only from a state no sequence reaches is `Checked`, with upstream's wording, and the counterexample
follows as story steps (`tests/verify/unreached.rs`, `Dial`):

```text
Dial.InRange is required to be proved, and is only checked

  ✓ Dial.InRange (invariant): checked, looked at 40 times
      not proved: Double breaks it from DialState { level: 541 }, a state the rules allow
      No sequence that was run reaches that state. If none can, say so in an invariant, and this one is proved.
      From that state, as a story:
        story.scenario()
            .clock(Timestamp::parse("1970-01-01T00:00:01.810Z").unwrap())
            // from DialState { level: 541 }, a state the rules allow
            .when(Double)
            .then(&Dial::at("one"), [1082])
  11 sequences run
```

## How it relates to Verify

A `Prove<A>` is a `Prover`, which `Verify::prove` takes. `Verify` runs the proofs first, then searches as
always:

- A rule is `Standing::Proved` when its proof is `Proved` for every command, it holds on the initial state, every
  command is proved to leave a state its type allows and the initial state is one (`Proof::fits`; otherwise
  `Unproved::Leaves` or `Unproved::StartsOutside`), the search does not break it, and the proof covers the
  model as `Verify` runs it:
  - no decision of the model reads the aggregate (a decision may record on what it reads, and proving
    decisions is not ported)
  - every service `Verify::provide`s is a `.context::<T>()` of the proof
  - every command the model's aggregate lists has a `CommandProof`, and a `Row` in the rule, of its type

  A shortfall is a `Gap` in `Rule::unproved`. `Prove::<A>` decides every command in `A::Commands`, the list the
  model lowers too, so whatever sends a command of `A` (the search, a policy, a saga), the proof decides it, and
  a command is never its gap. A command `A` handles but does not list is decided by nothing in the model.
  `Prover` is a public trait: `Verify` checks a prover of your own against the model's list, by each command's
  type (`CommandProof::id`, `Row::id`), and a command it leaves out keeps the rule unproved (`Gap::Command`:
  "Take is a command of Purse that the proof does not cover: its prover left it out").
- Otherwise `Rule::unproved` holds the first failing command and its `Verdict`. The report prints it:
  - `not proved for Label: not supported: a symbolic Int formatted ({:?} or {})`
  - `not decided: …`
  - the violated counterexample as story steps
- `Prover::prove` returns a `Proven`: the `Proof`, and the command of each confirmed counterexample, at its
  time (`act(command).at(now)`). Those commands join the commands the search sends, which moves its clock to
  that time before it sends one (a `.clock(..)` step), unless its clock is past it. A violation from a
  reachable state then becomes an ordinary broken rule with its story, a rule broken only at later times
  included (`tests/rules/clock.rs`, `Futures`). The search starts at 2026-01-01 and its clock only moves forward:
  a counterexample at an earlier time is sent at the search's time, and a rule broken only at such times stays
  not proved, with the counterexample's `.clock(..)` (`Seasons`).
- A `Report` holds only plain data, and is `Send + Sync` (`a_report_crosses_threads`): a counterexample's
  state, command, events and context are their `Debug` text, since one report holds every aggregate's values,
  of every type. Its story steps are that text too, which is not always Rust: a `Str` or `String` field's
  `"a"` needs `.into()`, an `Int` field's `5` needs `.into()`, and a `Timestamp` field's bare
  `2030-07-02T10:21:22.818Z` needs `Timestamp::parse("..").unwrap()`; the `.clock(..)` line is Rust already.
  Writing values as Rust would need a trait of its own on every domain type. The values themselves are not
  lost: the command `Verify` sends is the counterexample's value, not its text.
- Two provers of one aggregate fail the verification.
- `require_proved` fails for a named rule that is only checked, not looked at, or missing.
- `accepted == Some(false)` fails the verification (upstream's `Explore.undone`).
- A `Death` is printed with its story. What it does to the verdict is `Verify::deaths`: by default
  (`Deaths::Shown`) it does not fail the verification by itself, as upstream: `Verify.aggregate` and
  `Verify.model` fail on broken rules and `undone` only, and `Induction.ts` takes a handler that dies as
  keeping every rule. `Deaths::Fail` makes each fail it ("Account.DepositMoney dies from a state the rules
  allow: attempt to add with overflow"), as `Proof::proved` and upstream's `Prove.proved` do. A death a
  sequence of the search reaches fails the verification whatever the setting ("the model's code never dies is
  broken: attempt to add with overflow", with the sequence's story), as a real-code failure on a sequence fails
  upstream's (`Explore.undone`). `Verify` catches it around that one sequence only: never around a proof.
- Without `prove`, `Verify` is unchanged.

## Lock files

Upstream keeps each rule's source text, and asks the solver about a rule whose text changed. Rust cannot run old
source again, so a rule is kept as **what it means** (`src/meaning.rs`):

- **Reading a rule.** The rule runs over a fresh state (a transition over a fresh `before` and `after`). Each
  **shape** of the state is the list of choices that built it: variants, presences and lengths. Per shape, the
  meaning is the disjunction of the conditions of the paths on which the rule returns `true`. It is written as
  SMT-LIB2, with the variables it reads (`var int state.level`). Variables are named after the value's path, so
  the text is stable while the rule and the state's type are. A rule the prover cannot read (it formats a
  symbolic value, say) is a `Meaning::Unread` with the reason. The lock keeps it by name only, and the report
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
  transition), update, a rule taken out, CI, a corrupt file, and a rule kept by name that gains its meaning.

## Where the commands come from

`Prove::<A>::new()` takes them from `A::Commands`, the type the model lowers too: `()`, one command, or a tuple of
up to six lists, nested for more. The library implements both traits on that type: `CommandList<A>`, which the
model lowers through, and `SymbolicCommands<A>`, which hands this crate each command with its `Symbolic` bound
(`EachSymbolicCommand::command::<C>`). This crate cannot implement a list trait of its own on the same types: one
impl for a single command (`impl<C: Command + Symbolic> Own<A> for C`) and one for tuples conflict here (E0119,
"upstream crates may add a new impl of trait `Command` for type `(_, _)`"), while in the library, which owns
`Command`, no tuple is one. A command that is not `Symbolic` makes `Prove::<A>::new()` fail to compile ("the
commands of `A` are not all `Symbolic`").

## Design of the explorer

**Explorer** (`src/explore/`). A thread-local `Run` holds a z3 solver and the decisions taken. At a symbolic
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

**Overflow is a branch.** The side on which `+ - * / %` or unary minus overflows panics with Rust's own message.
The other side asserts no overflow. A concrete `Int` uses `checked_*`. `Int` is `i64` with overflow checks on,
in release too.

**Obligations** (`src/prove/`). There is one exploration per command, plus one per (rule, command). On each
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
`.clock(Timestamp::parse("..").unwrap())`: first, so a history put under it runs at that time too, since a
story's clock only moves forward. A `Timestamp` in a state, command or context is any time `Timestamp::parse`
reads (years 0000 to 9999), so one a counterexample prints parses back, and adding a `Duration` to it overflows
only for a duration of some 290 million years.

The crate needs `panic = "unwind"`: the explorer ends a path by unwinding out of the domain's code. Under
`panic = "abort"` it does not compile (`compile_error!`).

## Verdicts, compared with upstream

| Upstream | Here | Meaning here |
| --- | --- | --- |
| `Proved` | `Proved` | Every feasible path explored, and none breaks it. No shape cut short, no solver `unknown`, nothing unsupported. |
| `Violated` | `Violated(Counterexample)` | A path breaks it, and the real code breaks it concretely too. |
| `Unconfirmed` | `Unconfirmed` | A path breaks it symbolically, and the concrete run does not. That points to a bug in `Int`/`Str` or nondeterminism. No test produces it. |
| `NotTranslated` | `NotTranslated{at,reason}` | The code did something with a symbolic value that is not followed; `at` is the domain's line (`Site`) when known. |
| `Bounded` | `Bounded` | A `Vec` was involved: no list of up to `vec_bound` items breaks it. |
| `Unknown` | `Unknown` | Solver `unknown` (10 s per question), more than `max_paths` paths, or a path longer than `max_depth` decisions. |
| `Misread` | `Misread` | Here: the code took other decisions when run again, so it is nondeterministic. |

## Tests

| file | what |
| --- | --- |
| `tests/account_proof.rs` | The example bank's `Account` (`examples/bank`, the `bank-domain` crate the library's stories run), on `Int`/`Str` against the real traits. It covers every verdict on it, `dies` for both overflows, `accepted`, and the same code run concretely. |
| `tests/rules/` | One small aggregate per verdict and feature, a file per topic. `verdicts.rs`: `accepted: Some(false)`, a violated transition, a `Vec` rule (`Bounded`), a `match` on an enum state. `not_followed.rs`: a `HashMap` keyed by known values looked up with a symbolic one (violated at the key), `NotTranslated` with the line (`Int::get`) and without (format), `Unknown` for a symbolic loop, `Misread`, every command of a nested `type Commands` list proved in the order listed. `ranges.rs`: an initial state out of its range, so nothing is proved (`Unproved::StartsOutside`). `clock.rs`: `NotTranslated` with the line for `Timestamp::millis` on the clock, a `decide` that reads `cx.now()` and an `evolve` that reads `envelope.at()` proved for every time, a deadline in the command compared with the clock (proved, and violated at a time past it without the check), an `evolve` that stores the commit time, a rule broken at some times only whose printed story reproduces it, `Verify` breaking a rule broken at later times only by sending the counterexample at its time, and leaving one broken before the search starts not proved. |
| `tests/derive.rs` | The derive on every shape, a range kept (proved) against one not kept (violated), `default` fields, and `allowed` (each field in its range, at its default). |
| `tests/upstream/` | Upstream's Verify tests that prove, mirrored (classified below): Counter proved and searched in one call, Escrow's rule true and not proved and Covered's proved, Counter's transition proved and broken, Gap's command that leaves the range, Deny's command never accepted, Lease's times and clock. |
| `tests/verify/` | `Verify` with the prover, a file per topic. `proved.rs`: `Proved`, `require_proved`, a listed command nothing or only a policy sends proved against, a command the aggregate does not list decided by nothing. `not_proved.rs`: a decision gap, a service gap, `NotTranslated` for formatting (no line), never accepted. `unreached.rs`: a rule checked with its counterexample. `account.rs`: the example bank's account broken by the command its proof found, its death shown. (`Deaths::Shown`/`Fail`, a death a sequence reaches, and a hand-written prover that leaves a command out are tested in the library, `src/verify/tests/deaths.rs` and `prover.rs`, with a stub prover.) |
| `tests/lock.rs` | Lock files (above). |
| `tests/concrete_cost.rs` | `Int` against `i64` where nothing is symbolic: about 4.5× in a debug test build. |

The library's own `cargo test` covers `Verify`'s side with a stub `Prover` and no solver
(`src/verify/tests/`): proved, why not, never accepted, two provers of one aggregate, a command a prover
leaves out, deaths a prover finds and a death a sequence reaches, a rule locked by name only, and a report
that is `Send + Sync`. It also covers the lock file format. The prover's own tests run only
with `-p alchemy-domain-prove`.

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
- **Contexts.** A request context is absent or any value of its type, for each `.context::<T>()`. One not
  declared is absent. Inside `Verify`, a `provide`d service that is not declared keeps the rule unproved.
- **Commands.** The commands are the ones the aggregate lists in `type Commands`: every one the model sends
  to it.

## Limits and soundness

- **Collections.** A `Vec` in the state, command or a context caps every rule of that aggregate at `Bounded`.
- **Loops.** A loop over a symbolic bound ends in `Unknown`.
- **No path merging.** Every branch forks, so independent `if`s are exponential, up to `max_paths`.
- **Multiplication.** Multiplying two symbolic values is slow: the Cart test takes about 9 s, four explorations of
  37 paths each.
- **Strings.** Only equality is followed. Nothing is concretized, so a symbolic value never collapses to one
  model value.
- **Control flow.** The explorer uses panics for it (a path left out, an unsupported operation). User code that
  `catch_unwind`s around domain logic would swallow them. `Verify`'s own catch (a death a sequence reaches) is
  around a concrete sequence, never around a proof.
- **The line of what is not followed.** An operator gives its caller's line through `#[track_caller]`.
  `Debug` and `Display` are called through the standard library, which does not pass the line on, so their
  verdict has no line (`at: None`) and names the command only.
- **Determinism.** It is checked by site and kind of decision. Value-level nondeterminism is caught only if the
  concrete confirmation disagrees.

## Decisions (`src/decision.rs` of the library): not ported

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

## Short of upstream's prover

- **Suggested invariants** (`Suggest.ts`): when a proof fails from an unreachable state, upstream proposes an
  invariant every command keeps that would make the rule proved. Not done. The report only says "say so in an
  invariant".
- **Induction over histories** (`Induction.ts`) and **relations** (`Relations.ts`): model-wide rules and
  relations across aggregates (`ModelBuilder::relation`) are only checked (`Unproved::Relation`).
- **Rewrites and compactions** (`Prove.rewriteProved`/`compactionProved`): not proved. A story refuses a rewrite
  whose replacement breaks an invariant when it runs one, as upstream's kernel does; nothing proves one ahead.
- **`unread`/`unkept`**: no analogues. A field's range is Rust code the prover runs (`Symbolic::allowed`), so none is unread; schema fit itself is proved ("the state stays one its type allows", `Proof::fits`), as upstream's `Row.fits`.
- **The conformance table**: there is no per-feature account of what the reader follows. Here that is
  `NotTranslated` at the line.
- **Decisions** (above): not ported.

## Upstream's Verify tests, classified

Each test of upstream's `packages/domain/test/` Verify, Transitions, Eventually, Guards, Walks, Time and
Relation files is (a) mirrored as a native test that asserts the same outcome, (b) not mirrorable, with the
reason, or (c) a gap, with what porting it takes. A test that is (a) with a part (c) mirrors what the port has
and leaves the rest to the gap. The mirrors that need no solver are the library's `tests/upstream/`; the ones
that prove are this crate's `tests/upstream/`; one module per upstream file in each, and each test names, in its
doc comment, the upstream test it mirrors. Upstream's explorer picks each command's input itself; a mirror gives
`Verify` the commands (`commands([..])`), and a proof varies them.

| file | upstream test | class | mirror, or why not |
| --- | --- | --- | --- |
| Verify | a model that keeps its rules is verified, and its sequences run on the real model | a | `tests/upstream/verify.rs` `a_model_that_keeps_its_rules_is_verified` (the port runs only the real model) |
| Verify | a broken rule fails with the sequence as a story to paste into a test | a | `tests/upstream/verify.rs` `a_broken_rule_fails_with_the_sequence_as_a_story`: both broken rules with their stories (a port bug, fixed: the search stopped at the first broken rule and reported the others `Checked`) |
| Verify | the implementation read is the one in the story's Layer, wherever its file is | b | which source file the TypeScript reader reads; the port reads no source |
| Verify | a model that does not do what the explorer read is not verified | b | agreement between the TypeScript reader and the code it read; the port runs the code |
| Verify | an aggregate is proved and searched in one call | a | `prove/tests/upstream/verify.rs` `an_aggregate_is_proved_and_searched_in_one_call`; `Count` also dies past the largest `i64`, where upstream's integers have none |
| Verify | a rule that is true and not proved says which state the proof started from | a | `prove/tests/upstream/verify.rs` `a_rule_true_and_not_proved_says_which_state_the_proof_started_from`; z3 starts `Capture` from `{ balance: 37, reserved: 54 }`, upstream's solver from `{ balance: 0, reserved: 1 }` |
| Transitions | a transition is proved for the commands that keep it, and broken by the one that does not | a, part c | `prove/tests/upstream/transitions.rs`, same name. (c): `CountsWhatItWasAsked` reads the command and `OnlyAnAdminClears` the sender; a `Transition` is `fn(&S, &S) -> bool`. Porting takes a transition over the step (before, command, request context, after), the prover giving it the command and contexts it already makes, and its lock meaning |
| Transitions | the explorer finds the shortest sequence that breaks a transition | a | `prove/tests/upstream/transitions.rs` `the_search_finds_the_shortest_sequence_that_breaks_a_transition` |
| Eventually | a rule that is false along the way holds in the end, past the commands a caller sends | a | `tests/upstream/eventually.rs` `a_rule_false_along_the_way_holds_in_the_end` |
| Eventually | a sequence that ends without it is found, and the check fails | a | `tests/upstream/eventually.rs` `a_sequence_that_ends_without_it_is_found` |
| Guards | a command that takes the state out of its schema is not proved | a | `prove/tests/upstream/guards.rs` `a_command_that_takes_the_state_out_of_its_range_is_not_proved` and `a_rule_only_proved_from_a_state_in_range_is_checked` (a port bug, fixed: a `range` was assumed of the state a proof starts from and never proved of the state a command leaves, so `Gap`'s rule was proved) |
| Guards | code the explorer cannot read fails the check | b | the TypeScript reader's unread code; the port's search runs Rust, and what the prover does not follow is `NotTranslated` (`tests/rules/not_followed.rs`) |
| Guards | a command that is never accepted proves nothing | a, part c | `prove/tests/upstream/guards.rs` `a_command_that_is_never_accepted_proves_nothing`: the proof fails it, and the search without one fails too (its rule never looked at). (c): upstream's explorer lists the commands no sequence gets accepted (`report.dead`); porting takes counting, per command, the sequences that record an event, and a report line for each command at zero |
| Guards | an event named like its aggregate is not read as the aggregate | b | how the TypeScript reader resolves names; Rust resolves them |
| Guards | invariants written outside the definition are refused, not passed over | b | where the TypeScript reader finds invariants in source; here they are `Aggregate::invariants()` |
| Guards | a policy that starts a session as someone is followed | b | a policy the TypeScript explorer follows or skips; the port's search runs every policy |
| Guards | a policy the explorer leaves out fails the check until it is allowed by name | b | the same: no policy is left out, so there is no `allow.skipped` |
| Guards | arithmetic JavaScript rounds is not proved as if it were exact | b | JavaScript floats; an `Int` is an `i64` and its arithmetic is checked |
| Walks | a rule that takes five commands to break is found by a walk, and not by two commands | a | `tests/upstream/walks.rs` `a_rule_five_commands_break_is_found_by_a_walk_and_not_by_two_commands` |
| Walks | the same seed walks the same way | a | `tests/upstream/walks.rs` `the_same_seed_walks_the_same_way` |
| Walks | verifying a model walks it unless told not to | a | `tests/upstream/walks.rs` `verifying_a_model_walks_it_unless_told_not_to` |
| Time | times are compared, moved and measured, and the clock in decide is the command's time | a, part c | `prove/tests/upstream/time.rs` `times_are_compared_and_moved_and_the_clock_in_decide_is_the_commands_time`. (c): `Grant` moves `now` by the command's `days`, and a `Timestamp` moves by a concrete `Duration` only (the mirror grants a fixed term): porting takes a span of symbolic milliseconds; `ARenewalAddsATerm` reads the command (the transition gap above); `DateTime.distance` has no counterpart yet. A renewal past year 9999 leaves a time `Timestamp::parse` does not read, which the proof reports (upstream's `DateTime` has no last year) |
| Time | a month is not read, and neither is the clock outside decide | b | a `Timestamp` has no months, and the clock is only `cx.now()` and `envelope.at()`: neither can be written |
| Time | a predicted decision reads the clock as the time it is predicted at | a | `prove/tests/upstream/time.rs` `a_decision_reads_the_clock_as_the_time_it_is_made_at` (`decide` with a `Cx` at that time: `predict` is not ported) |
| Time | a command reads the clock as the time it is handled at | a | `prove/tests/upstream/time.rs` `a_command_reads_the_clock_as_the_time_it_is_handled_at` |
| Relation | relations that each side's decisions keep are proved together | a, part c | `tests/upstream/relation/` `relations_each_sides_decisions_keep_are_checked`. (c): proving relations (Relations.ts) and decisions; porting takes the relation prover over every choice of instances, and the decision prover |
| Relation | a model whose declarations are thunks is proved as if given its props directly | b | lazy TypeScript declarations; a Rust model is built once |
| Relation | a relation too weak to prove itself is checked, and says what the proof fails on | a, part c | `tests/upstream/relation/` `a_relation_is_checked_and_asking_for_it_to_be_proved_fails`; what the proof fails on is the relation prover (c) |
| Relation | a relation one decision breaks fails with the commands that break it | a | `tests/upstream/relation/` `a_relation_one_decision_breaks_fails_with_the_commands_that_break_it` |
| Relation | an aggregate's own command that breaks a relation is named by the proof and found by the search | a, part c | `tests/upstream/relation/` `an_aggregates_own_command_that_breaks_a_relation_is_found_by_the_search`; the proof naming it is the relation prover (c) |

Counts: Verify 4 a, 2 b. Transitions 2 a (one with a part c). Eventually 2 a. Guards 2 a (one with a part c), 6 b. Walks 3 a. Time
3 a (one with a part c), 1 b. Relation 4 a (three with a part c), 1 b.

Other gaps the mirrors found, none a fault in what is ported: a `Timestamp` stops at year 9999, as `Timestamp::parse` does, so an aggregate that moves a stored time forward without bound (a lease only granted and renewed) is never proved here, where upstream's `DateTime` has no last year; porting takes a symbolic time wider than `parse` reads, with counterexample steps written as `Timestamp::from_millis(..)` past it. Upstream's explorer picks command inputs itself
(`Verify.aggregate(Counter)` needs no commands), where `Verify` is given them; `Explore.check`'s `outcomes`
(the story to each event a command can record) and its walks summary (seed, count, longest) are not reported.

## Measured timings

All on this machine, `cargo test -j4 -p alchemy-domain-prove`, test profile, the tests of a file running in
parallel (so a proof's time is approximate; the report prints each run's own):

| | time |
| --- | --- |
| Account: 4 commands, 1 invariant, 1 transition | about 0.9 s |
| Count: 3 commands, 1 invariant, 1 transition | about 160 ms |
| Orders: enum state, 2 commands | about 190 ms |
| Tallies: 5 commands that are not followed or are nondeterministic | about 0.5 s |
| Cart: `Vec` bound 2, `price * quantity` | about 9 s |
| `tests/verify/`: 11 tests, proofs and searches | about 3 s |
| `tests/lock.rs`: 8 tests | about 0.3 s |
| `tests/upstream/`: 10 upstream mirrors, proofs and searches | about 0.5 s |
| the library's `tests/upstream/` (no solver): 11 upstream mirrors | about 0.05 s |
| the whole crate's tests | about 15 s wall clock, z3 and the tests already built |
