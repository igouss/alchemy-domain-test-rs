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
| `alchemy-domain-test` | `symbolic`: `Int`, `Str`, `Symbolic`, `choose`, `assume`, the `backend` seam; `verify`: `Verify` with `require_proved` and `lock`, and `verify::prover`: `Prover`, the proof reports, and how a report writes what a run did (`panic_message`; a counterexample's story steps are `story::ScriptStep`s) | nothing (feature `derive`: the derive crate) |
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
Verify::new(&InMemory::new(bank())).commands([..]).prove(Prove::<Account>::new()..).require_proved([RuleId::new("Account", "NeverOverdrawn")]).lock("verify.lock").check();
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
    dies: Int addition overflowed
      state:   AccountState { owner: None, balance: 9223372036854767616, flagged: false }
      command: DepositMoney { account_id: "", amount: 8193 }
      context: CurrentActor absent
      now:     1997-08-28T17:19:39.010Z
      sent as: "" at version 0
  ✗ WithdrawMoney: 44 paths, accepted (93.29ms)
    dies: Int subtraction overflowed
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
    Story::new()
        .when(DepositMoney { account_id: "", amount: -26 })

  ✗ Account.NeverOverdrawn (invariant): broken, looked at 65 times
  ✓ Account.AFlaggedAccountStaysFlagged (transition): proved, looked at 65 times
  ! Account.DepositMoney dies: Int addition overflowed, on DepositMoney { account_id: "", amount: 8193 } from AccountState { owner: None, balance: 9223372036854767616, flagged: false }, a state the rules allow
      Story::new()
          .clock(Timestamp::parse("1997-08-28T17:19:39.010Z").unwrap())
          // from AccountState { owner: None, balance: 9223372036854767616, flagged: false }, a state the rules allow
          .when(DepositMoney { account_id: "", amount: 8193 })  // dies: Int addition overflowed
  ! Account.WithdrawMoney dies: Int subtraction overflowed, on WithdrawMoney { account_id: "", amount: -2305843009213693968 } from AccountState { owner: None, balance: 6917529027641082115, flagged: false }, a state the rules allow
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
        Story::new()
            .clock(Timestamp::parse("1970-01-01T00:00:01.810Z").unwrap())
            // from DialState { level: 541 }, a state the rules allow
            .when(Double)
            .then(&Dial::at("one"), [1082])
  11 sequences run
```

## Contents

- [How it relates to Verify](docs/how-it-relates-to-verify.md)
- [Lock files](docs/lock-files.md)
- [Where the commands come from](docs/where-the-commands-come-from.md)
- [Design of the explorer](docs/design-of-the-explorer.md)
- [Verdicts, compared with upstream](docs/verdicts-compared-with-upstream.md)
- [Tests](docs/tests.md)
- [What a proof assumes (`Proof::assumptions`)](docs/what-a-proof-assumes.md)
- [Limits and soundness](docs/limits-and-soundness.md)
- [Decisions (`src/decision.rs` of the library): not ported](docs/decisions-not-ported.md)
- [Short of upstream's prover](docs/short-of-upstreams-prover.md)
- [Upstream's Verify tests, classified](docs/upstreams-verify-tests-classified.md)
- [Measured timings](docs/measured-timings.md)
