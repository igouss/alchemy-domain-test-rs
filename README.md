# alchemy-domain-test

Given/when/then stories and rule verification for event-sourced domain models, in Rust.
A port of the testing framework of [`@alchemy.run/domain`](https://alchemy.run/domain) (`Story` and `Verify`),
with the small domain kernel the stories need to run a model in memory. Beyond upstream, it specifies and verifies
systems that are not event-sourced too, through a driver (see "Systems that are not event-sourced").

## A model

Commands ask for a change, the aggregate decides it, and events record what happened. The example bank
(`examples/bank`, the `bank-domain` crate the tests run), abridged:

```rust
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum AccountEvent {
    AccountOpened { customer_id: Str, owner: Str, tax_id: Redacted<Str> },
    MoneyDeposited { amount: Cents, balance_after: Int },
    MoneyWithdrawn { amount: Cents, balance_after: Int },
    ..
}

#[derive(Clone, Debug, Default, PartialEq, Message, Symbolic)]
pub enum AccountState { #[default] Unopened, Open(Open), Closed }
#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct Open { pub customer_id: Str, pub owner: Str, pub balance: Int, pub frozen: Option<Str>, pub today: Today }

#[derive(Block)]   // named once, by its type: `Account`, as streams (`Account/a-1`), reports and proofs name it
pub struct Account;
impl Aggregate for Account {
    type State = AccountState;
    type Event = AccountEvent;
    type Commands = (OpenAccount, DepositMoney, WithdrawMoney, FreezeAccount, CloseAccount);   // what it decides: one command, (A, B, ..) up to six (nest for more), or ()
    fn evolve(state: AccountState, event: &AccountEvent, envelope: &Envelope<'_>) -> AccountState {
        match (state, event) {
            (_, AccountEvent::AccountOpened { customer_id, owner, .. }) => AccountState::Open(Open { .. }),
            (_, AccountEvent::AccountClosed) => AccountState::Closed,
            (AccountState::Open(mut open), event) => { open.apply(event, envelope.at()); AccountState::Open(open) }
            (state, _) => state,
        }
    }
    fn invariants() -> Vec<Invariant<AccountState>> {
        vec![Invariant::new("NeverOverdrawn", |account| account.balance() >= 0), ..]
    }
}

// Its name is its tag; it is sent by CurrentActor (as upstream's middleware `provides`: sent without it, it
// dies), refused with a DepositRejection, and replies a Balance. Left out: `()`, `Never` and `()`.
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
        .aggregate(Transfer)
        ..
        .build()
}
```

Balances and ids are `Int` and `Str`, this crate's values: they hold an `i64` and a string in a story, print as
those do, and are symbolic while a prover runs the same code (see "Proving an aggregate's rules"). An amount is
the bank's own `Cents`, an `Int` made from a `u32` (`#[symbolic(range = 0..=4_294_967_295)]`), so no command
carries a negative one and a proof assumes none. A domain that is never proved can hold `i64` and `String` as well.

`use alchemy_domain_test::prelude::*;` brings what a domain crate and its tests use routinely: the traits
the blocks implement (with their derives: `Message`, `Symbolic`, `Block`, `Command`, `Query`, `View`, `Projection`, `Stream`,
`Policy`, `Saga`, `Signal`), the values handlers are handed, and
`Model`, `Story` (with `#[story]`, which writes a story's literals as their places' types), `InMemory` (the
model a story runs on) and `Verify`. Everything else has one home, a module named for its concept, and is imported
from there: `projection::Input`, `stream::StreamWrites`, `query::{Page, PageRequest, Take}`, `story::StoryFailure`,
`verify::{Report, RuleId, Standing}`, `model::{DefinitionError, DefinitionProblem}`, and so on. The crate's
documentation lists the modules.

Every block is named once, by its type, as its `Block::NAME`: the derive of a block that only declares names it
(`#[derive(View)]`, `#[derive(Policy)]`, ..), and `#[derive(Block)]` names one whose trait is implemented by hand (an
aggregate, a rewrite, a compaction); `name = ".."` keeps a stored name apart from the Rust name. A command's name
is its tag (upstream's `_tag`), and a decision's is its command's, as upstream's is: the name reports, proofs and
problems give it.

`build` checks the declaration and returns every problem in a `DefinitionError`, each a `DefinitionProblem` (its
`Display` is the message). A name is one type: two
aggregates, views, sagas, decisions or other blocks of one name are a problem, and so is a consumer (a view, a
policy, a projection, a rewrite, a compaction) that names a source by a type other than the model's of that
name. Aggregates and views share one namespace of streams (`name/id`), and a query is called beside them, the
streams and the aggregates' commands, so a view, a stream or a query named like another of those is a problem
(upstream's `DuplicateName`: `Two entities are named 'X'`), and no aggregate's or view's name may hold a `/`. A
query waits for (`Query::waits_for`) only projections, views and streams of the model (upstream's `UnknownWait`). A command has one decider: the aggregate that lists it in
its `type Commands`, or the decision whose command it is; two are upstream's `ImplementedTwice` (`Deposit is implemented by Account and by the decision Deposit`), and an aggregate that lists one twice is a problem too. A command nothing in the model decides
fails the step that sends it (`nothing in the model Bank decides C`), or ends the task that does with a defect. A step, a command, or a saga an `Effects` call starts, that
names a type the model does not hold under its name fails the step, or ends the task with a defect, rather than
reading another type's data. A read of such a type (`Effects::state`, `view`, `entries`, or `World` in a rule)
finds what the model recorded for it, which is nothing: the initial state, no view key, no entries.

## Guide

- [Stories](docs/stories.md)
- [Policies, sagas, external systems](docs/policies-sagas-external-systems.md)
- [Views](docs/views.md)
- [Decisions](docs/decisions.md)
- [Projections and streams](docs/projections-and-streams.md)
- [Queries](docs/queries.md)
- [Rewrites and compactions](docs/rewrites-and-compactions.md)
- [Sealed values and the vault](docs/sealed-values-and-the-vault.md)
- [Telemetry](docs/telemetry.md)
- [Rules](docs/rules.md)
- [Models defined at run time](docs/models-defined-at-run-time.md)
- [Running a model outside a story](docs/running-a-model-outside-a-story.md)
- [Systems that are not event-sourced](docs/systems-that-are-not-event-sourced.md)
- [Conventions](docs/conventions.md)
- [What is not ported](docs/what-is-not-ported.md)
- [Beyond upstream](docs/beyond-upstream.md)
- [Notes](docs/notes.md)
- [Contributing: the one gate and its pre-commit hook](CONTRIBUTING.md)
