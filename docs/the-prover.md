Up: [README.md](../README.md)

## The prover: feature `prove`

What a proof assumes, what it cannot do and how it compares with upstream's; how to prove rules in `Verify` is
[Proving an aggregate's rules](proving-rules.md).

The `prove` feature of `alchemy-domain-test` (`alchemy_domain_test::prove::Prove`) proves an aggregate's rules by **running the real `decide`, `evolve` and rule code symbolically**, with z3. It
runs the library's own traits: `Aggregate`, `Handles`, `Invariant`, `Transition`, `Cx` and `Envelope`. It
does not read source. Domain code is ordinary Rust over `alchemy_domain_test::symbolic::Int` and `Str`. In a story, a test
or production these hold concrete values. In a proof they hold z3 terms.

```text
cargo test -j4 --features prove                  # every test, the prover's below among them
cargo test -j4 --features prove --test rules     # one of the prover's test binaries: account_proof, derive, lock, rules, upstream, verify
cargo test -j4 --features prove -- --nocapture   # printing every proof
```

### Layout, and why

| crate or feature | holds | depends on |
| --- | --- | --- |
| `alchemy-domain-test` | `symbolic`: `Int`, `Str`, `Symbolic`, `choose`, `assume`, and the crate-private `backend` seam; `verify`: `Verify` with `require_proved` and `lock`, and `Unproved`; `prove`: the proof reports (`Proof`, `Verdict`, `Counterexample`, `Death`, `Gap`; a counterexample's story steps are `story::ScriptStep`s) | nothing (feature `derive`: the derive crate) |
| `alchemy-domain-derive` | `#[derive(Symbolic)]` (with `#[derive(Message)]` and `#[story]`), on syn | syn, quote, proc-macro2 |
| feature `prove` of `alchemy-domain-test`: `prove::Prove` (src/prove/prover/) | the explorer, the z3 backend, `Prove<A>`, `Limits`, `Unsupported`, `SymbolicCommands` (what `Prove::new` asks of an aggregate's commands), rule meanings for locks, and `Verify::prove` | `z3 =0.25.0` (`gh-release`) |

**The values live in the library, the solver does not.**

- A domain crate names `Int`, `Str` and `Symbolic` without z3. In a story they are concrete and never leave the
  library.
- An operation with a symbolic operand goes through `backend::Backend`, a trait the prover implements and installs
  on its thread while it runs domain code. Without one, no symbolic value can exist.
- The other option was making z3 a dependency of the library without a feature, which would make it a dependency of every domain crate.
- The other option was a third, dependency-free `values` crate:
  - The orphan rule needs `impl Symbolic for Redacted<T>` in the crate that defines one of the two.
  - Domain crates already depend on the library for `Aggregate`.
  - A third crate would add a dependency to the library and buy nothing.

The seam is crate-private: `backend::{Backend, Handle, Known, Arith, Compare}`. A backend speaks `Known`
values (a value known as it is, or the handle of the term it stands for) and never builds an `Int` or a `Str`
itself. It is what the prover implements; domain code never needs it.

**Proof reports live in the library too** (`Proof`, `Verdict`, `Counterexample`, `Death`, …). There is one
verdict type: the prover produces it, and `Verify` reads it.

The library keeps zero dependencies by default. z3 is a dependency of the `prove` feature only. Its z3-sys
build script **downloads a prebuilt Z3 from GitHub** at build time (about 67 MB), so a clean build with the feature
needs network access. Without `--features prove`, nothing builds z3, and the prover's tests are not run: the gate
runs the workspace's tests, clippy and docs with the default features and again with `prove`.

The feature needs `panic = "unwind"` (the default): a path ends by unwinding out of the domain's code, and under
`panic = "abort"` it does not compile. And it needs a target z3 publishes a prebuilt library for: Linux (glibc),
macOS or Windows, on x86-64 or arm64; not wasm32.

### Using it

```rust
# use alchemy_domain_test::prove::Prove;
# use alchemy_domain_test::prelude::*;
# use alchemy_domain_test::prove::Proof;
# use bank_domain::Account;
# mod shown {
#     use alchemy_domain_test::prelude::*;
#     #[derive(Clone, Debug, PartialEq, Symbolic)]
#     pub struct Open { pub balance: Int }
#[derive(Clone, Debug, Default, PartialEq, Symbolic)]
pub enum AccountState { #[default] Unopened, Open(Open), Closed }   // every variant is explored

#[derive(Clone, Debug, PartialEq, Symbolic)]
pub struct Turn {                         // tests/rules/ranges.rs
    pub id: Str,
    #[symbolic(range = 1..=5)]            // a narrow integer
    pub level: Int,
}
# }

// type Commands = ((OpenAccount, DepositMoney, ..), (DebitTransfer, ..), RecordSettlement); in `impl Aggregate for Account`
let proof: Proof = Prove::new(Account)  // every command Account lists, each `Symbolic`, sent with
    .run();                                // any value of each request context it declares (its `context`)
# assert_eq!(proof.aggregate(), "Account");
```

`Verify` runs the same proof beside its search and requires rules to be proved, as upstream's does: see
[Proving an aggregate's rules](proving-rules.md).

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
- `Infallible`, which has no value, so a path that needs one is left out

What a report looks like (`tests/account_proof.rs`, on the example bank's `Account`):

```text
Account (7.40s)
  ✓ OpenAccount: 30 paths, accepted (60.17ms)
  ✓ ChangeOwner: 30 paths, accepted (35.26ms)
  ✗ DepositMoney: 72 paths, accepted (133.25ms)
    dies: Int addition overflowed
      state:   Open(Open { customer_id: "", owner: "", balance: 9223372036854772992, frozen: None, today: Today { day: "1080-05-30T18:28:09.344Z", withdrawn: -9223372036854675807 } })
      command: DepositMoney { account_id: "", amount: 4773 }
      context: CurrentActor absent
      now:     1970-06-07T19:50:16.833Z
      sent as: "" at version 0
  ✓ WithdrawMoney: 56 paths, accepted (434.25ms)
  ✓ FreezeAccount: 32 paths, accepted (43.27ms)
  ✓ CloseAccount: 40 paths, accepted (58.86ms)
  ✓ DebitTransfer: 98 paths, accepted (181.41ms)
  ✗ CreditTransfer: 46 paths, accepted (80.96ms)
    dies: Int addition overflowed
      …
  …
  the state stays one its type allows
    ✓ OpenAccount: proved (30 paths, 76.27ms)
    ✓ ChangeOwner: proved (30 paths, 38.86ms)
    ✓ DepositMoney: proved (72 paths, 163.01ms)
    …
  invariant NeverOverdrawn
    ✓ OpenAccount: proved (30 paths, 57.41ms)
    ✓ ChangeOwner: proved (30 paths, 38.32ms)
    ✓ DepositMoney: proved (72 paths, 159.60ms)
    ✓ WithdrawMoney: proved (56 paths, 454.92ms)
    ✓ FreezeAccount: proved (32 paths, 46.58ms)
    ✓ CloseAccount: proved (40 paths, 57.11ms)
    ✓ DebitTransfer: proved (98 paths, 222.47ms)
    ✓ CreditTransfer: proved (46 paths, 85.95ms)
    ✓ RefundTransfer: proved (46 paths, 88.21ms)
    ✓ RecordSettlement: proved (46 paths, 94.61ms)
  invariant WithinDailyLimit
    …
  transition AClosedAccountStaysClosed
    ✓ OpenAccount: proved (30 paths, 56.01ms)
    …
  transition AFrozenAccountStaysFrozen
    …
  transition MoneyLeavesOnlyByWithdrawalOrTransfer
    …
  transition OnlyAnAgentChangesTheOwner
```

An amount is the bank's `Cents`, at least 0 and at most a `u32` (`#[symbolic(range = 0..=4_294_967_295)]`), so
money coming in cannot overdraw an account and money going out cannot overflow; a balance near the largest `i64`
still overflows `balance + amount`, a death the proof finds and shows.

The same aggregate in `Verify` (`tests/verify/account.rs`): every rule is `Proved`, and the deaths the proof
found are shown with their stories, without failing it by themselves. A rule a proof breaks from a state the
search reaches is broken by the command the proof found (`Overdrafts` in the same file):

```text
  ✓ Account.NeverOverdrawn (invariant): proved, looked at 22 times
  ✓ Account.WithinDailyLimit (invariant): proved, looked at 22 times
  ✓ Account.AClosedAccountStaysClosed (transition): proved, looked at 20 times
  ✓ Account.AFrozenAccountStaysFrozen (transition): proved, looked at 20 times
  ✓ Account.MoneyLeavesOnlyByWithdrawalOrTransfer (transition): proved, looked at 20 times
  ✓ Account.OnlyAnAgentChangesTheOwner (transition): proved, looked at 20 times
  ! Account.DepositMoney dies: Int addition overflowed, on DepositMoney { account_id: "", amount: 8320 } from Open(Open { customer_id: "!0!", owner: "", balance: 9223372036854775556, frozen: None, today: Today { day: "1080-05-30T18:28:09.344Z", withdrawn: -9223372036854675807 } }), a state the rules allow
      Story::new()
          .clock("1980-03-29T20:19:00.225Z")
          // from Open(Open { customer_id: "!0!", owner: "", balance: 9223372036854775556, frozen: None, today: Today { day: "1080-05-30T18:28:09.344Z", withdrawn: -9223372036854675807 } }), a state the rules allow
          .provide(Customer("!0!"))
          .when(DepositMoney { account_id: "", amount: 8320 })  // dies: Int addition overflowed
  ! Account.CreditTransfer dies: Int addition overflowed, …
  …
  25 sequences run
```

The bank's `ContactDetails` keeps a customer's address sealed under their key (`Sealed<Str>`), and its rule reads
whose key that is, never the address: `AnAddressIsSealedForItsCustomer` is proved, as upstream's is
(`tests/verify/contact.rs`). A sealed value in a proof is any subject and any value, sealed (see
[what a proof assumes](prover/what-a-proof-assumes.md)); without the subject check in `decide`, the proof shows the
command that sets an address sealed for someone else (`Lax` in the same file):

```text
  ✓ ContactDetails.AnAddressIsSealedForItsCustomer (transition): proved, looked at 20 times
  11 sequences run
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

### Contents

- [How it relates to Verify](prover/how-it-relates-to-verify.md)
- [Lock files](prover/lock-files.md)
- [Where the commands come from](prover/where-the-commands-come-from.md)
- [Design of the explorer](prover/design-of-the-explorer.md)
- [Verdicts, compared with upstream](prover/verdicts-compared-with-upstream.md)
- [Tests](prover/tests.md)
- [What a proof assumes (`Proof::assumptions`)](prover/what-a-proof-assumes.md)
- [Limits and soundness](prover/limits-and-soundness.md)
- [Decisions (`src/decision.rs`): not ported](prover/decisions-not-ported.md)
- [Short of upstream's prover](prover/short-of-upstreams-prover.md)
- [Upstream's Verify tests, classified](prover/upstreams-verify-tests-classified.md)
- [Measured timings](prover/measured-timings.md)
