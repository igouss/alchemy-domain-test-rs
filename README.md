# alchemy-domain-test

Executable given/when/then stories and rule verification for Rust domain models and applications.

- **Stories (`Story`)** check concrete examples against an in-memory event-sourced model (`InMemory`) or any
  non-event-sourced service behind a `Driver` (`AppDriver`, `WireApp`), exploring conflicting concurrent orders
  and failing on any unaccounted outcome.
- **Verification (`Verify`)** searches command sequences, runs seeded walks with fault injection, and integrates
  with `proptest`, `bolero` (property tests / libFuzzer / Kani), and zero-dependency `#[cfg(kani)]` proofs over
  plain Rust types (`i64`, `u32`, `String`, `Timestamp`, `Redacted<T>`, `Sealed<T>`).
- **Pasteable counterexamples:** every broken invariant, transition, panic, or conformance divergence prints as
  a `Story::new()...` regression test.

Below, `Withdraw` forgets to check the balance: the story passes, and `Verify` prints the one withdrawal that
overdraws, as a story that, pasted, fails on the rule.

```rust test_harness
use alchemy_domain_test::prelude::*;
use std::convert::Infallible;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum AccountEvent { Deposited { amount: i64 }, Withdrew { amount: i64 } }

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Balance { pub balance: i64 }

#[derive(Debug, Block)]
pub struct Account;

impl Aggregate for Account {
    type State = Balance;
    type Event = AccountEvent;
    type Commands = (Deposit, Withdraw);
    fn evolve(account: Balance, event: &AccountEvent, _: &Envelope<'_>) -> Balance {
        match event {
            AccountEvent::Deposited { amount } => Balance { balance: account.balance + amount },
            AccountEvent::Withdrew { amount } => Balance { balance: account.balance - amount },
        }
    }
    fn invariants() -> Vec<Invariant<Balance>> {
        vec![Invariant::new("NeverOverdrawn", rule!(|account| account.balance >= 0))]
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub struct Deposit { pub account: String, pub amount: i64 }

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub struct Withdraw { pub account: String, pub amount: i64 }

impl Handles<Deposit> for Account {
    fn target(deposit: &Deposit) -> String { deposit.account.clone() }
    fn decide(_: &Balance, deposit: &Deposit, _: &Cx<'_>) -> Result<Vec<AccountEvent>, Infallible> {
        Ok(vec![AccountEvent::Deposited { amount: deposit.amount }])
    }
}

impl Handles<Withdraw> for Account {
    fn target(withdraw: &Withdraw) -> String { withdraw.account.clone() }
    fn decide(_: &Balance, withdraw: &Withdraw, _: &Cx<'_>) -> Result<Vec<AccountEvent>, Infallible> {
        Ok(vec![AccountEvent::Withdrew { amount: withdraw.amount }])   // the bug: no balance check
    }
}

fn bank() -> Result<Model, DefinitionError> {
    Model::builder("Bank").aggregate(Account).build()
}

#[test]
#[story]   // writes "a-1" as the String its field is
fn withdraws_what_was_deposited() -> Result<(), DefinitionError> {
    let account = Account::at("a-1");
    Story::new()
        .when(Deposit { account: "a-1", amount: 10 })
        .then(&account, [AccountEvent::Deposited { amount: 10 }])
        .when(Withdraw { account: "a-1", amount: 10 })
        .then(&account, [AccountEvent::Withdrew { amount: 10 }])
        .check_on(&InMemory::new(bank()?));
    Ok(())
}

#[test]
#[story]
fn verify_finds_the_overdraft() -> Result<(), DefinitionError> {
    use alchemy_domain_test::verify::{RuleId, RuleKind, Standing};

    let bank = InMemory::new(bank()?);
    let failed = Verify::new(&bank)
        .commands([act(Deposit { account: "a-1", amount: 10 }), act(Withdraw { account: "a-1", amount: 30 })])
        .run()
        .expect_err("a withdrawal overdraws");

    let rule = failed
        .report()
        .rule(&RuleId::new("Account", "NeverOverdrawn"))
        .expect("rule reported");
    assert_eq!(rule.kind(), RuleKind::Invariant);
    assert_eq!(rule.standing(), Standing::Broken);
    assert_eq!(rule.breach().expect("a breach").commands(), 1);

    // `Verify` prints the shortest counterexample as a story you can paste into a regression test:
    let regression = Story::new()
        .when(Withdraw { account: "a-1", amount: 30 })
        .then(&Account::at("a-1"), [AccountEvent::Withdrew { amount: 30 }])
        .holds_rule("Account", "NeverOverdrawn");
    let failure = regression.outcome_on(&bank).expect_err("regression fails on the broken rule");
    assert_eq!(failure.step(), 3);
    Ok(())
}
```

The same stories also specify a system that is not event-sourced, run through a driver of the application
itself. <!-- test: tests/stories/specs/both.rs::the_crud_bank_holds_every_story -->

## Install

```toml
[dev-dependencies]
alchemy-domain-test = "0.1"
```

A domain crate whose model implements this crate's traits outside its tests takes it in `[dependencies]`. The
minimum supported Rust version is 1.95. Features:

- `derive` (default): derives (`Message`, `Command`, `Block`, `View`, `Projection`, `Query`, `Policy`, `Saga`) and `#[story]`.
- `proptest`: `Verify::proptest()`, stateful trace generators, and inductive single-step checkers.
- `bolero`: `Verify::bolero()`, `all_commands`, and stateful trace generators for `cargo test`, `libFuzzer`, or Kani.
- `serde`: `Serialize` / `Deserialize` for core value types (`Timestamp`, `Redacted`, `Page`, `PageOptions`).
- `wire`: JSON wire-protocol driver (`driver::WireApp`, `driver::WireTransport`; enables `serde`).
- `wasm`: internal JavaScript binding for [wasm/](wasm/README.md) (not a Rust API).

## Examples

- [examples/bank](examples/bank/src/lib.rs): event-sourced bank (aggregates, views, projections, queries, policies, sagas, rewrites, compactions)
- [examples/todo](examples/todo/src/lib.rs): non-event-sourced CRUD service behind `AppDriver` + reference model
- [examples/people](examples/people/src/lib.rs): `Sealed<T>` personal data and key shredding
- [tests/proptest_verifier.rs](tests/proptest_verifier.rs) & [tests/bolero_verifier.rs](tests/bolero_verifier.rs): property-testing and fuzzing harnesses

## Guides

API signatures and examples live in rustdoc (`cargo doc --open`). The guides cover semantics and recipes:

- [Verifying your app](docs/verifying-your-app.md): copy-pasteable recipes for event-sourced and SQL/HTTP apps
- [Stories](docs/stories.md) and [Rules](docs/rules.md): execution orders, faults, invariant enforcement, and locks
- [Systems that are not event-sourced](docs/systems-that-are-not-event-sourced.md): `AppDriver` and differential conformance
- Domain building blocks: [Views](docs/views.md), [Decisions](docs/decisions.md), [Projections and streams](docs/projections-and-streams.md), [Queries](docs/queries.md), [Policies, sagas, external systems](docs/policies-sagas-external-systems.md), [Rewrites and compactions](docs/rewrites-and-compactions.md), [Sealed values and the vault](docs/sealed-values-and-the-vault.md)
- Runtime & layout: [Telemetry](docs/telemetry.md), [Running a model outside a story](docs/running-a-model-outside-a-story.md), [Conventions](docs/conventions.md)

## Against upstream

Ports `Story` and `Verify` from [`@alchemy.run/domain`](https://alchemy.run/domain) along with the in-memory
event-sourced kernel. Upstream's own Story tests run unchanged on this runtime compiled to WebAssembly: at
upstream commit `d34f7d08`, 250 pass (153 of them run a story on the wasm runtime), 1 fails under Node for want
of Bun, and 2 are skipped ([conformance/](conformance/README.md)). See
[what is not ported](docs/what-is-not-ported.md) and [beyond upstream](docs/beyond-upstream.md).

## Contributing

```sh
ALCHEMY_REPO=/path/to/alchemy cargo xtask gates full
```

The pre-commit hook accepts a commit whose tree that run passed. See [CONTRIBUTING.md](CONTRIBUTING.md).
