# alchemy-domain-prove

Proves an aggregate's rules by **running the real `decide`, `evolve` and rule code symbolically**, with z3. It
runs the library's own traits: `Aggregate`, `Handles`, `Invariant`, `Transition`, `Cx` and `Envelope`. It
does not read source. Domain code is ordinary Rust over `alchemy_domain_test::symbolic::Int` and `Str`. In a story, a test
or production these hold concrete values. In a proof they hold z3 terms.

```text
cargo test -j4 -p alchemy-domain-prove                  # every test below; about 25 s, 9 s of it the Cart test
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
pub enum AccountState { #[default] Unopened, Open(Open), Closed }   // every variant is explored

#[derive(Clone, Debug, PartialEq, Symbolic)]
pub struct Turn {                         // tests/rules/ranges.rs
    pub id: Str,
    #[symbolic(range = 1..=5)]            // a narrow integer
    pub level: Int,
}

// type Commands = ((OpenAccount, DepositMoney, ..), (DebitTransfer, ..), RecordSettlement); in `impl Aggregate for Account`
let proof: Proof = Prove::new(Account)  // every command Account lists, each `Symbolic`
    .context::<CurrentActor>()             // cx.get::<CurrentActor>(): absent, or any value
    .run();

// or, as upstream's Verify does it:
Verify::new(&InMemory::new(bank())).commands([..]).prove(Prove::new(Account)..).require_proved([RuleId::new("Account", "NeverOverdrawn")]).lock("verify.lock").check();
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
Account (5.21s)
  ✓ OpenAccount: 26 paths, accepted (51.57ms)
  ✗ DepositMoney: 40 paths, accepted (69.40ms)
    dies: Int addition overflowed
      state:   Open(Open { customer_id: "", owner: "", balance: 9223372036854771713, frozen: None, today: Today { day: "1081-07-11T11:06:36.416Z", withdrawn: -9223372036854675807 } })
      command: DepositMoney { account_id: "", amount: 8192 }
      context: CurrentActor absent
      now:     1979-04-07T14:27:20.706Z
      sent as: "" at version 0
  ✗ WithdrawMoney: 49 paths, accepted (405.97ms)
    dies: Int addition overflowed
      state:   Open(Open { customer_id: "", owner: "", balance: 16, frozen: None, today: Today { day: "1970-01-01T00:00:00.000Z", withdrawn: -9223372036854758800 } })
      command: WithdrawMoney { account_id: "", amount: -9223372036854775679 }
      context: CurrentActor absent
      now:     1970-01-01T07:00:33.408Z
      sent as: "" at version 6
  ✓ FreezeAccount: 28 paths, accepted (36.21ms)
  ✓ CloseAccount: 34 paths, accepted (45.59ms)
  ✗ DebitTransfer: 60 paths, accepted (104.74ms)
    dies: Int subtraction overflowed
      …
  …
  the state stays one its type allows
    ✓ OpenAccount: proved (26 paths, 58.45ms)
    ✓ DepositMoney: proved (40 paths, 78.91ms)
    ✓ WithdrawMoney: proved (49 paths, 433.54ms)
    ✓ FreezeAccount: proved (28 paths, 40.57ms)
    ✓ CloseAccount: proved (34 paths, 45.45ms)
    …
  invariant NeverOverdrawn
    ✓ OpenAccount: proved (26 paths, 46.57ms)
    ✗ DepositMoney: violated (8 paths, 18.15ms)
        state:   Open(Open { customer_id: "", owner: "", balance: 5, frozen: None, today: Today { day: "1969-12-31T23:59:59.973Z", withdrawn: 37 } })
        command: DepositMoney { account_id: "", amount: -26 }
        context: CurrentActor absent
        now:     1970-01-01T00:00:00.038Z
        sent as: "" at version 37
        events:  [MoneyDeposited { amount: -26, balance_after: -21 }]
        after:   Open(Open { customer_id: "", owner: "", balance: -21, frozen: None, today: Today { day: "1969-12-31T23:59:59.973Z", withdrawn: 37 } })
    ✓ WithdrawMoney: proved (49 paths, 405.36ms)
    ✓ FreezeAccount: proved (28 paths, 39.29ms)
    ✓ CloseAccount: proved (34 paths, 45.43ms)
    ✓ DebitTransfer: proved (60 paths, 150.26ms)
    …
  invariant WithinDailyLimit
    …
  transition AClosedAccountStaysClosed
    ✓ OpenAccount: proved (26 paths, 49.18ms)
    …
  transition AFrozenAccountStaysFrozen
    …
```

The same aggregate in `Verify` (`tests/verify/account.rs`):

- `AClosedAccountStaysClosed` and `AFrozenAccountStaysFrozen` are `Proved`.
- The deposit the proof found is sent by the search to the account its solver named, the empty id, which the
  test opens first; it breaks `NeverOverdrawn` there. A story shows it:

```text
Account.NeverOverdrawn (invariant) is broken: Account/ is Open(Open { customer_id: "ann", owner: "ann", balance: -26, frozen: None, today: Today { day: "2026-01-01T00:00:00.000Z", withdrawn: 0 } })
  The sequence that breaks it, as a story:
    Story::new()
        .provide(Customer("ann"))
        .when(OpenAccount { account_id: "", owner: "ann", tax_id: <redacted> })
        .when(DepositMoney { account_id: "", amount: -26 })

  ✗ Account.NeverOverdrawn (invariant): broken, looked at 88 times
  ✓ Account.WithinDailyLimit (invariant): proved, looked at 88 times
  ✓ Account.AClosedAccountStaysClosed (transition): proved, looked at 88 times
  ✓ Account.AFrozenAccountStaysFrozen (transition): proved, looked at 88 times
  ! Account.DepositMoney dies: Int addition overflowed, on DepositMoney { account_id: "", amount: 8192 } from Open(Open { customer_id: "", owner: "", balance: 9223372036854771713, frozen: None, today: Today { day: "1081-07-11T11:06:36.416Z", withdrawn: -9223372036854675807 } }), a state the rules allow
      Story::new()
          .clock("1979-04-07T14:27:20.706Z")
          // from Open(Open { customer_id: "", owner: "", balance: 9223372036854771713, frozen: None, today: Today { day: "1081-07-11T11:06:36.416Z", withdrawn: -9223372036854675807 } }), a state the rules allow
          .when(DepositMoney { account_id: "", amount: 8192 })  // dies: Int addition overflowed
  ! Account.WithdrawMoney dies: Int addition overflowed, on WithdrawMoney { account_id: "", amount: -9223372036854775679 } from Open(Open { customer_id: "", owner: "", balance: 16, frozen: None, today: Today { day: "1970-01-01T00:00:00.000Z", withdrawn: -9223372036854758800 } }), a state the rules allow
      …
  95 sequences run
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
            .clock("1970-01-01T00:00:01.810Z")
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
