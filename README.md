# alchemy-domain-test

Given/when/then stories and rule verification for event-sourced domain models, in Rust.
A port of the testing framework of [`@alchemy.run/domain`](https://alchemy.run/domain) (`Story` and `Verify`),
with the small domain kernel the stories need to run a model in memory.

## A model

Commands ask for a change, the aggregate decides it, and events record what happened:

```rust
use alchemy_domain_test::*;

#[derive(Clone, Debug, PartialEq)]
pub enum AccountEvent {
    MoneyDeposited { amount: i64, balance_after: i64 },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccountState { pub balance: i64 }

pub struct Account;
impl Aggregate for Account {
    const NAME: &'static str = "Account";
    type State = AccountState;
    type Event = AccountEvent;
    fn evolve(mut state: AccountState, event: &AccountEvent) -> AccountState {
        let AccountEvent::MoneyDeposited { balance_after, .. } = event;
        state.balance = *balance_after;
        state
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DepositMoney { pub account_id: String, pub amount: i64 }
#[derive(Clone, Debug, PartialEq)]
pub enum DepositRejection { TooLarge { max: i64 } }
#[derive(Clone, Debug, PartialEq)]
pub struct Balance { pub balance: i64 }

impl Command for DepositMoney {
    type Aggregate = Account;
    type Rejection = DepositRejection;
    type Reply = Balance;
    fn target(&self) -> String { self.account_id.clone() }
}

impl Handles<DepositMoney> for Account {
    fn decide(state: &AccountState, cmd: &DepositMoney, _: &Cx<'_>) -> Result<Vec<AccountEvent>, DepositRejection> {
        if cmd.amount > 10_000 {
            return Err(DepositRejection::TooLarge { max: 10_000 });
        }
        Ok(vec![AccountEvent::MoneyDeposited { amount: cmd.amount, balance_after: state.balance + cmd.amount }])
    }
    fn reply(state: &AccountState, _: &DepositMoney) -> Balance { Balance { balance: state.balance } }
}

pub fn bank() -> Model {
    Model::new("Bank").aggregate::<Account>().build().unwrap()
}
```

## Stories

A story is given/when/then over the real model, in memory. Policies, sagas and views run for real.
It fails on any event, rejection, external call or saga defect it does not account for, so a passing story
has accounted for every outcome.

```rust
#[test]
fn deposits_and_replies_with_the_balance() {
    let account = Account::at("a-1");
    Story::new(bank())
        .scenario()
        .given(&account, [AccountEvent::MoneyDeposited { amount: 50, balance_after: 50 }])
        .when(DepositMoney { account_id: "a-1".into(), amount: 100 })
        .then(&account, [AccountEvent::MoneyDeposited { amount: 100, balance_after: 150 }])
        .replied(Balance { balance: 150 })
        .when(DepositMoney { account_id: "a-1".into(), amount: 20_000 })
        .rejected(DepositRejection::TooLarge { max: 10_000 })
        .check();
}
```

`rejected` and `replied` type-check against the last `when`: they take only that command's `Rejection` and `Reply`.

| Step | What it does |
| --- | --- |
| `given(ref, events)` | Records history. It reaches views, never policies. |
| `when(command)` | Sends a command, then runs every policy and saga until the model settles. |
| `then(ref, events)` / `then_nothing(ref)` | The next events committed on that stream. Every committed event needs one. |
| `any_order([..])` / `in_order([..])` | Group events inside a `then` when the model does not order them. They nest. |
| `rejected(r)` / `replied(v)` | The last command's rejection or reply. An unasserted rejection fails the story. |
| `state(ref, state)` / `state_is(ref, fn)` | An aggregate's state: the whole state, or a predicate over the fields that matter. |
| `view::<V>(key, state)` / `view_is` / `view_none` | A view key's state. |
| `provide(service)` / `provide_with(fn)` | Stands in for middleware: `decide` reads it with `cx.get::<T>()`. |
| `clock(at)` / `advance(duration)` | Moves time forward: scheduled commands and saga waits that are due fire. |
| `call(\|op: &Op\| ..)`, `succeed` / `fail` / `die` | Check the arguments of a call to a stubbed operation, then answer it. `*_as("tag", ..)` when several wait. |
| `returned::<Op>(v)` / `failed::<Op>(e)` | How a real call (through `Story::adapter`) ended. |
| `start::<S>`, `signal::<S, G>`, `saga::<S>(key, status)` | Start a saga, complete a signal it waits on, check where a run is. |

A story runs **every order of concurrent work that can matter**: when several policies or saga steps that touch
the same stream are ready at once, it replays once per order, and every run must pass. A failure in another order
says which writer ran before which.

A failure prints the whole story:

```text
Then: on Account/a-1
  expected [MoneyWithdrawn { amount: 30, balance_after: 60 }]
  actual   [MoneyWithdrawn { amount: 30, balance_after: 70 }]

  ✓ 1 Given      Account/a-1: MoneyDeposited { amount: 100, balance_after: 100 }
  ✓ 2 When       WithdrawMoney { account_id: "a-1", amount: 30 }
  ✗ 3 Then       Account/a-1: expected MoneyWithdrawn { amount: 30, balance_after: 60 }
                              got      MoneyWithdrawn { amount: 30, balance_after: 70 }
  events so far
    Account/a-1: MoneyDeposited → MoneyWithdrawn
```

## Policies, sagas, external systems

```rust
impl Policy for FraudScreening {
    const NAME: &'static str = "FraudScreening";
    type Source = Account;
    async fn react(&self, cx: Effects, trigger: Trigger<Account>) {
        if let Ok(scored) = cx.call(Score { account_id: trigger.source.id().into() }).await {
            if scored.risk > 80 {
                let _ = cx.send(FlagAccount { account_id: trigger.source.id().into() }).await;
            }
        }
    }
}
```

`Effects` sends commands, calls operations, starts sagas, schedules commands (`schedule_in`), reads state and
views, and in a saga sleeps and waits for signals (`wait_for::<Approval>(timeout)`). See `tests/support/`
for a bank with a view, two policies and a transfer saga with a compensation, and `tests/` for its stories.

## Rules

A story checks one example. A rule says what is always true, and `Verify` looks for a sequence that breaks it:
an aggregate's `invariants()` and `transitions()`, and a model's `.invariant(..)`, `.eventually(..)` and `.sometimes(..)`.

```rust
Verify::new(&story)
    .commands([act(DepositMoney { .. }), act(WithdrawMoney { .. })])
    .answers::<Score>([Ok(Scored { risk: 5 }), Ok(Scored { risk: 99 }), Err(ScoringUnavailable)])
    .check();
```

It runs every sequence of up to `depth` commands (default 2) with every answer given for each stubbed call, then
seeded random walks with random orders of concurrent work, letting the clock run out after each. A failure prints
the shortest sequence found, as the steps of a story to paste in as a regression test.

## Conventions

How to lay out a domain crate. `tests/support/` follows them.

- One block per file, named `<noun>_<kind>.rs`: `account_aggregate.rs`, `deposit_money_command.rs`. The kinds are
  `_aggregate`, `_command`, `_view`, `_policy`, `_saga`, `_external` and `_model`, plus `_context` and `_rejection`.
  The kind is in the file name only: the type is `DepositMoney`, not `DepositMoneyCommand`. Plain values
  (`balance.rs`, `money.rs`) and helpers keep plain names.
- An aggregate file holds the aggregate, its state, its event enum and its rules. Events are one enum per
  aggregate, so they live there and not with the command that records them.
- A command file holds the command, its `Handles` impl, and the rejections and reply only it returns. A rejection
  or reply several commands share gets its own file.
- An external file holds the operations of one system (`fraud_check_external.rs`), with their outputs and errors.
  A saga file holds the saga, its input, its rejection and the signals it waits on.
- A block's implementation sits in its file (`impl Policy for TransferExecution` in `transfer_execution_policy.rs`),
  unless it touches infrastructure. The adapter of an operation lives in the server crate.
- Folders are subdomains (`account/`, `transfer/`). A folder's `mod.rs` only declares its files and re-exports
  them (`pub use deposit_money_command::*;`), so a block is `account::DepositMoney` whatever file it is in.
  The model and the request context (`bank_model.rs`, `current_actor_context.rs`) sit at the crate root.
- The domain crate depends only on this crate and `std`. Async runtimes, HTTP, databases and payment providers
  belong to the server crate.
- One domain crate per model (bounded context). A second model is a second domain crate in the workspace; one
  server can host several.

## What is not ported

- **Proofs.** The original proves rules with an SMT solver by reading the TypeScript source. Here a rule is
  `Checked` in the sequences run, never `Proved`. Lock files and `require: { proved }` go with it.
- **Fault injection** in `Verify` (events delivered twice, saga steps run twice).
- **Blocks**: decisions, queries, projections and streams, rewrites, compactions, the vault (`shred`), Apis and hosting.
  Their steps (`query`, `emitted`, `streamed`, `rewrite`, `compact`, `shred`) are absent.
- A real call cannot be asserted as `died`: an adapter returns `Result`, and a panic in one is a panic of the test.

## Notes

- The crate has no dependencies. Messages derive `Clone, Debug, PartialEq`: a story compares them with `==` and
  prints them with `{:?}`. A message's tag is the first word of that: an enum's variant, or a struct's name.
- Where the TypeScript original matches a state or a call's arguments field by field, pass a closure:
  `state_is(&account, |state| state.balance == 70)`, `call(|score: &Score| score.amount == 2000)`.
- The runtime is single-threaded and needs no async executor: `check()` runs on the calling thread. Use
  `scenario.run().await` under your own executor when an adapter needs its reactor.
