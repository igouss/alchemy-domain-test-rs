Up: [prove/README.md](../README.md)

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
- A `Report` holds only plain data, and is `Send + Sync` (checked as it compiles, in `src/verify/tests/mod.rs`): a counterexample's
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
  allow: Int addition overflowed"), as `Proof::proved` and upstream's `Prove.proved` do. A death a
  sequence of the search reaches fails the verification whatever the setting ("the model's code never dies is
  broken: Int addition overflowed", with the sequence's story), as a real-code failure on a sequence fails
  upstream's (`Explore.undone`). `Verify` catches it around that one sequence only: never around a proof.
- Without `prove`, `Verify` is unchanged.

