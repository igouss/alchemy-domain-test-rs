# alchemy-domain-test

Write examples of how your domain model should behave as Rust tests, and the rules it must always keep: the crate
searches for the shortest sequence of commands that breaks a rule, and prints it as a test to paste.

Commands ask for a change, an aggregate decides it, and events record what happened. Below, `Withdraw` forgets
to check the balance: the story passes, and `Verify` prints the one withdrawal that overdraws, as a story that,
pasted, fails on the rule.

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
    let bank = InMemory::new(bank()?);
    let failed = Verify::new(&bank)
        .commands([act(Deposit { account: "a-1", amount: 10 }), act(Withdraw { account: "a-1", amount: 30 })])
        .run()
        .expect_err("a withdrawal overdraws");
    let breach = failed.report().breaches().next().expect("a rule broken");
    assert_eq!(breach.sequence().to_string(), r#"Story::new()
    .when(Withdraw { account: "a-1", amount: 30 })
    .then(&Account::at("a-1"), [AccountEvent::Withdrew { amount: 30 }])
    .holds_rule("Account", "NeverOverdrawn")"#);
    let pasted = Story::new()
        .when(Withdraw { account: "a-1", amount: 30 })
        .then(&Account::at("a-1"), [AccountEvent::Withdrew { amount: 30 }])
        .holds_rule("Account", "NeverOverdrawn");
    let failure = pasted.outcome_on(&bank).expect_err("pasted, it fails on the rule");
    assert_eq!(failure.reason(), "Holds: Account.NeverOverdrawn (invariant) is broken after step 1: Account/a-1 is Balance { balance: -30 }");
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

- `derive` (default): the derives, and `#[story]`.
- `prove`: proves an aggregate's rules for every state and input, by running its own code symbolically with z3;
  a model it proves holds this crate's `Int` and `Str` where it would hold `i64` and `String`. <!-- test: tests/account_proof.rs::the_same_code_runs_concretely -->
  It downloads a prebuilt z3 as it builds, needs `panic = "unwind"`, and builds on Linux (glibc), macOS and
  Windows, on x86-64 or arm64.
- `wasm`: not a Rust API. The JavaScript binding [wasm/](wasm/README.md) builds on it into an npm package, which
  runs upstream's own tests on this runtime.

## Against upstream

The crate ports `Story` and `Verify`, the testing framework of the TypeScript library
[`@alchemy.run/domain`](https://alchemy.run/domain), with the event-sourced domain kernel a story needs to run a
model in memory. Upstream's own Story tests run unchanged on this crate's runtime compiled to WebAssembly: at
upstream commit `d34f7d08`, 250 pass (153 of them run a story on the wasm runtime; the rest exercise upstream
only), 1 fails under Node for want of Bun, and 2 are skipped ([conformance/](conformance/README.md)). Every other
case of upstream's tests in scope is traced to the Rust tests that pin it, or to one of three lists of
[what is not ported](docs/what-is-not-ported.md):

- [Planned](docs/not-ported-planned.md)
- [Not applicable to a Rust test library](docs/not-ported-not-applicable.md)
- [Rust idioms and deliberate differences](docs/not-ported-rust-idioms.md)

[Beyond upstream](docs/beyond-upstream.md) is what this crate adds: drivers, and stories and verification of what a
client sees, on any of them.

## Guides

- [Stories](docs/stories.md): steps, the orders a story runs, what a failure prints
- [Rules](docs/rules.md): what `Verify` searches, and enforcing invariants
- [Proving an aggregate's rules](docs/proving-rules.md): the prover
- [Policies, sagas, external systems](docs/policies-sagas-external-systems.md)
- [Views](docs/views.md), [Decisions](docs/decisions.md), [Projections and streams](docs/projections-and-streams.md), [Queries](docs/queries.md)
- [Rewrites and compactions](docs/rewrites-and-compactions.md), [Sealed values and the vault](docs/sealed-values-and-the-vault.md)
- [Telemetry](docs/telemetry.md)
- [Running a model outside a story](docs/running-a-model-outside-a-story.md)
- [Systems that are not event-sourced](docs/systems-that-are-not-event-sourced.md): drivers, and verifying one
- [Conventions](docs/conventions.md)

## Contributing

One command runs every check CI runs, and needs upstream's checkout, at the commit
`conformance/upstream.toml` names, in `ALCHEMY_REPO`:

```sh
ALCHEMY_REPO=/path/to/alchemy cargo xtask gates full
```

The pre-commit hook accepts a commit whose tree that run passed. [CONTRIBUTING.md](CONTRIBUTING.md) says the rest.
