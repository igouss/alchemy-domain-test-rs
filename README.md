# alchemy-domain-test

Given / when / then stories and rule verification for event-sourced domain models, in Rust: a port of the
testing framework of [`@alchemy.run/domain`](https://alchemy.run/domain) (`Story` and `Verify`), with the small
domain kernel the stories need to run a model in memory. Beyond upstream, the same stories specify and verify
systems that are not event-sourced, through a driver of the application itself. <!-- test: tests/stories/specs/both.rs::the_crud_bank_holds_every_story -->

## A model and a story

Commands ask for a change, the aggregate decides it, and events record what happened. The example bank
(`examples/bank`), abridged:

```rust
use alchemy_domain_test::prelude::*;
use std::convert::Infallible;
# use alchemy_domain_test::DefinitionError;
# use bank_domain::{Cents, CurrentActor};

#[derive(Clone, Debug, PartialEq, Message)]
pub enum AccountEvent {
    AccountOpened { customer_id: Str, owner: Str, tax_id: Redacted<Str> },
    MoneyDeposited { amount: Cents, balance_after: Int },
    MoneyWithdrawn { amount: Cents, balance_after: Int },
    AccountClosed,
}

#[derive(Clone, Debug, Default, PartialEq, Message, Symbolic)]
pub enum AccountState { #[default] Unopened, Open(Open), Closed }
#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct Open { pub customer_id: Str, pub owner: Str, pub balance: Int }

#[derive(Block)]   // named once, by its type: `Account`
pub struct Account;
impl Aggregate for Account {
    type State = AccountState;
    type Event = AccountEvent;
    type Commands = (OpenAccount, DepositMoney);   // what it decides
    fn evolve(state: AccountState, event: &AccountEvent, _: &Envelope<'_>) -> AccountState {
        match (state, event) {
            (_, AccountEvent::AccountOpened { customer_id, owner, .. }) => {
                AccountState::Open(Open { customer_id: customer_id.clone(), owner: owner.clone(), balance: Int::new(0) })
            }
            (_, AccountEvent::AccountClosed) => AccountState::Closed,
            (AccountState::Open(open), AccountEvent::MoneyDeposited { balance_after, .. } | AccountEvent::MoneyWithdrawn { balance_after, .. }) => {
                AccountState::Open(Open { balance: *balance_after, ..open })
            }
            (state, _) => state,
        }
    }
    fn invariants() -> Vec<Invariant<AccountState>> {
        vec![Invariant::new("NeverOverdrawn", rule!(|account| account.balance() >= 0))]
    }
}
# #[derive(Clone, Debug, PartialEq, Message, Command)]
# #[command(context = CurrentActor, reply = Balance)]
# pub struct OpenAccount { pub account_id: Str, pub owner: Str, pub tax_id: Redacted<Str> }
# impl Handles<OpenAccount> for Account {
#     fn target(command: &OpenAccount) -> String { command.account_id.to_string() }
#     fn decide(state: &AccountState, command: &OpenAccount, cx: &Cx<'_, CurrentActor>) -> Result<Vec<AccountEvent>, Infallible> {
#         let CurrentActor::Customer(customer_id) = cx.context() else { return Ok(vec![]) };
#         Ok(match state {
#             AccountState::Unopened => vec![AccountEvent::AccountOpened {
#                 customer_id: customer_id.clone(),
#                 owner: command.owner.clone(),
#                 tax_id: command.tax_id.clone(),
#             }],
#             AccountState::Open(_) | AccountState::Closed => vec![],
#         })
#     }
#     fn reply(state: &AccountState, _: &OpenAccount) -> Balance { Balance { balance: state.balance() } }
# }
# pub enum Refusal { NotOpen, NotOwner }
# impl From<Refusal> for DepositRejection {
#     fn from(refusal: Refusal) -> DepositRejection {
#         match refusal {
#             Refusal::NotOpen => DepositRejection::NotOpen,
#             Refusal::NotOwner => DepositRejection::NotOwner,
#         }
#     }
# }
# impl AccountState {
#     pub fn open_for(&self, actor: &CurrentActor) -> Result<&Open, Refusal> {
#         match (self, actor) {
#             (AccountState::Open(open), CurrentActor::Customer(customer)) if *customer != open.customer_id => Err(Refusal::NotOwner),
#             (AccountState::Open(open), _) => Ok(open),
#             (AccountState::Unopened | AccountState::Closed, _) => Err(Refusal::NotOpen),
#         }
#     }
#     pub fn balance(&self) -> Int {
#         match self {
#             AccountState::Open(open) => open.balance,
#             AccountState::Unopened | AccountState::Closed => Int::new(0),
#         }
#     }
# }

// Sent by a CurrentActor: a story that has not provided one does not compile.
#[derive(Clone, Debug, PartialEq, Message, Command, Symbolic)]
#[command(context = CurrentActor, rejection = DepositRejection, reply = Balance)]
pub struct DepositMoney { pub account_id: Str, pub amount: Cents }
#[derive(Clone, Debug, PartialEq, Message)]
pub enum DepositRejection { NotOpen, NotOwner, TooLarge { max: Cents } }
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Balance { pub balance: Int }

impl Handles<DepositMoney> for Account {
    fn target(command: &DepositMoney) -> String { command.account_id.to_string() }   // the instance it is for
    fn decide(state: &AccountState, command: &DepositMoney, cx: &Cx<'_, CurrentActor>) -> Result<Vec<AccountEvent>, DepositRejection> {
        let open = state.open_for(cx.context())?;   // open, and the caller's own unless staff: NotOpen, NotOwner
        let max = Cents::new(10_000);
        if command.amount > max {
            return Err(DepositRejection::TooLarge { max });
        }
        Ok(vec![AccountEvent::MoneyDeposited { amount: command.amount, balance_after: open.balance + command.amount }])
    }
    fn reply(state: &AccountState, _: &DepositMoney) -> Balance { Balance { balance: state.balance() } }
}

pub fn bank() -> Result<Model, DefinitionError> {
    Model::builder("Bank")
        .aggregate(Account)
        .build()
}

#[story]   // with #[test] over it, a test
fn deposits_up_to_the_limit_into_ones_own_account() -> Result<(), DefinitionError> {
    let account = Account::at("a-1");
    Story::new()
        .provide(CurrentActor::Customer("sam"))
        .when(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" })
        .then(&account, [AccountEvent::AccountOpened { customer_id: "sam", owner: "sam", tax_id: "tax-sam" }])
        .replied(Balance { balance: 0 })
        .when(DepositMoney { account_id: "a-1", amount: 100 })
        .then(&account, [AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }])
        .replied(Balance { balance: 100 })
        .when(DepositMoney { account_id: "a-1", amount: 20_000 })
        .rejected(DepositRejection::TooLarge { max: 10_000 })
        .provide(CurrentActor::Customer("kim"))
        .when(DepositMoney { account_id: "a-1", amount: 5 })
        .rejected(DepositRejection::NotOwner)
        .check_on(&InMemory::new(bank()?));
    Ok(())
}
# fn main() -> Result<(), DefinitionError> {
#     deposits_up_to_the_limit_into_ones_own_account()
# }
```

A story fails on any event, rejection, external call or saga death that no step accounts for, so a story that
passes has accounted for every outcome. A rule says what is always true: `Verify` searches sequences of commands
for the shortest one that breaks it, and prints it as a story to paste into a test (see [Rules](docs/rules.md)).

Balances and ids are `Int` and `Str`, this crate's values: they hold an `i64` and a string in a story, and are
symbolic while the prover runs the same code to prove the rules for every state and input (see
[Proving an aggregate's rules](docs/proving-rules.md)). A domain that is never proved can hold `i64` and `String`. <!-- test: tests/account_proof.rs::the_same_code_runs_concretely -->

`use alchemy_domain_test::prelude::*;` brings the crate's root: what a domain crate and its tests write
routinely. Everything else has one home, a module named for its concept.

## Features

- `derive` (on by default): the derives, and `#[story]`.
- `prove`: the prover, which runs the domain's own code symbolically with z3. It downloads a prebuilt z3 as it
  builds, needs `panic = "unwind"`, and builds on Linux (glibc), macOS and Windows, on x86-64 or arm64.
- `wasm`: the JavaScript binding [wasm/](wasm/README.md) builds into an npm package, which runs upstream's own
  tests against this runtime. It is not a Rust API.

## Guide

- [Stories](docs/stories.md): steps, the orders a story runs, what a failure prints
- [Rules](docs/rules.md): what `Verify` searches, and enforcing invariants
- [Proving an aggregate's rules](docs/proving-rules.md): the prover
- [Policies, sagas, external systems](docs/policies-sagas-external-systems.md)
- [Views](docs/views.md), [Decisions](docs/decisions.md), [Projections and streams](docs/projections-and-streams.md), [Queries](docs/queries.md)
- [Rewrites and compactions](docs/rewrites-and-compactions.md), [Sealed values and the vault](docs/sealed-values-and-the-vault.md)
- [Telemetry](docs/telemetry.md), [Spans the runtime does not open](docs/spans-the-runtime-does-not-open.md)
- [Running a model outside a story](docs/running-a-model-outside-a-story.md)
- [Systems that are not event-sourced](docs/systems-that-are-not-event-sourced.md): drivers, and verifying one
- [Conventions](docs/conventions.md), [Notes](docs/notes.md)
- Against upstream: [What is not ported](docs/what-is-not-ported.md), [Differences](docs/differences-from-upstream.md), [Beyond upstream](docs/beyond-upstream.md)
- [Contributing: the one gate and its pre-commit hook](CONTRIBUTING.md)
