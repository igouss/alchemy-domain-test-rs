# alchemy-domain-test

Given/when/then stories and rule verification for event-sourced domain models, in Rust.
A port of the testing framework of [`@alchemy.run/domain`](https://alchemy.run/domain) (`Story` and `Verify`),
with the small domain kernel the stories need to run a model in memory. Beyond upstream, it specifies and verifies
systems that are not event-sourced too, through a driver (see "Systems that are not event-sourced"). <!-- test: tests/stories/specs/both.rs::the_crud_bank_holds_every_story --> <!-- test: tests/verification/todo/invariants.rs::the_shortest_sequence_that_breaks_an_invariant_is_a_story -->

## A model

Commands ask for a change, the aggregate decides it, and events record what happened. The example bank
(`examples/bank`, the `bank-domain` crate the tests run), abridged:

```rust
use alchemy_domain_test::prelude::*;
# use alchemy_domain_test::model::DefinitionError;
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

#[derive(Block)]   // named once, by its type: `Account`, as streams (`Account/a-1`), reports and proofs name it
pub struct Account;
impl Aggregate for Account {
    type State = AccountState;
    type Event = AccountEvent;
    type Commands = (OpenAccount, DepositMoney);   // what it decides: one command, (A, B, ..) up to six (nest for more), or ()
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
#     fn decide(state: &AccountState, command: &OpenAccount, cx: &Cx<'_, CurrentActor>) -> Result<Vec<AccountEvent>, Never> {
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
        .build()
}
# #[story]
# fn main() -> Result<(), DefinitionError> {
#     let account = Account::at("a-1");
#     Story::new()
#         .provide(CurrentActor::Customer("sam"))
#         .when(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" })
#         .then(&account, [AccountEvent::AccountOpened { customer_id: "sam", owner: "sam", tax_id: "tax-sam" }])
#         .replied(Balance { balance: 0 })
#         .when(DepositMoney { account_id: "a-1", amount: 100 })
#         .then(&account, [AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }])
#         .replied(Balance { balance: 100 })
#         .when(DepositMoney { account_id: "a-1", amount: 20_000 })
#         .rejected(DepositRejection::TooLarge { max: 10_000 })
#         .provide(CurrentActor::Customer("kim"))
#         .when(DepositMoney { account_id: "a-1", amount: 5 })
#         .rejected(DepositRejection::NotOwner)
#         .check_on(&InMemory::new(bank()?));
#     Ok(())
# }
```

Balances and ids are `Int` and `Str`, this crate's values: they hold an `i64` and a string in a story, print as
those do, and are symbolic while a prover runs the same code (see [Proving an aggregate's rules](docs/proving-rules.md)). <!-- test: src/symbolic/int.rs::tests::computes_and_compares_like_i64 --> <!-- test: tests/bank/reads.rs::a_read_fails_when_it_finds_other_than_nothing_or_a_state_it_expects --> <!-- test: tests/account_proof.rs::the_account_is_proved_as_far_as_it_holds --> <!-- test: tests/account_proof.rs::the_same_code_runs_concretely --> An amount is
the bank's own `Cents`, an `Int` made from a `u32` (`#[symbolic(range = 0..=4_294_967_295)]`), so no command
carries a negative one and a proof assumes none. <!-- test: tests/account_proof.rs::the_account_is_proved_as_far_as_it_holds --> A domain that is never proved can hold `i64` and `String` as well. <!-- test: tests/verification/decisions/deciding.rs::a_decisions_command_records_on_each_instance_replies_and_rejects -->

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
aggregate, a rewrite, a compaction); `name = ".."` keeps a stored name apart from the Rust name. <!-- test: tests/stories/failures/definitions.rs::a_declaration_lists_every_problem --> <!-- test: tests/stories/failures/definitions.rs::a_command_of_another_type_of_the_model_s_aggregate_name_fails_the_step --> A command's name
is its tag (upstream's `_tag`), and a decision's is its command's, as upstream's is: the name reports, proofs and
problems give it. <!-- test: tests/platform/dynamic/stories.rs::a_derived_message_tagged_apart_from_its_name_is_named_by_its_tag --> <!-- test: tests/verification/decisions/definition.rs::a_command_has_one_decider --> <!-- test: tests/verification/decisions/verifying.rs::verify_runs_a_decisions_command_like_any_other --> <!-- test: tests/account_proof.rs::the_account_is_proved_as_far_as_it_holds -->

`build` checks the declaration and returns every problem in a `DefinitionError`, each a `DefinitionProblem` (its
`Display` is the message). <!-- test: tests/stories/failures/definitions.rs::a_declaration_lists_every_problem --> <!-- test: src/definition/tests.rs::name_and_duplicate_problems_name_the_clash --> A name is one type: two
aggregates, views, sagas, decisions or other blocks of one name are a problem, and so is a consumer (a view, a
policy, a projection, a rewrite, a compaction) that names a source by a type other than the model's of that
name. <!-- test: tests/stories/failures/definitions.rs::a_declaration_lists_every_problem --> <!-- test: tests/stories/failures/definitions.rs::a_name_is_one_type_and_one_stream_namespace --> <!-- test: tests/verification/decisions/definition.rs::a_command_has_one_decider --> <!-- test: tests/stories/failures/definitions.rs::a_view_s_source_is_the_model_s_block_of_its_type --> <!-- test: tests/stories/failures/definitions.rs::a_consumer_s_source_and_a_saga_s_name_are_the_model_s_one_type --> Aggregates and views share one namespace of streams (`name/id`), and a query is called beside them, the
streams and the aggregates' commands, so a view, a stream or a query named like another of those is a problem
(upstream's `DuplicateName`: `Two entities are named 'X'`), and no aggregate's or view's name may hold a `/`. <!-- test: tests/stories/failures/definitions.rs::a_name_is_one_type_and_one_stream_namespace --> A
query waits for (`Query::waits_for`) only projections, views and streams of the model (upstream's `UnknownWait`). <!-- test: tests/platform/dynamic/checks.rs::a_query_waits_only_for_what_the_model_holds --> A command has one decider: the aggregate that lists it in
its `type Commands`, or the decision whose command it is; two are upstream's `ImplementedTwice` (`Deposit is implemented by Account and by the decision Deposit`), and an aggregate that lists one twice is a problem too. <!-- test: tests/verification/decisions/definition.rs::a_command_has_one_decider --> <!-- test: tests/verification/decisions/definition.rs::an_aggregate_lists_a_command_once --> A command nothing in the model decides
fails the step that sends it (`nothing in the model Bank decides C`), or ends the task that does with a defect. <!-- test: tests/stories/failures/definitions.rs::a_command_of_an_aggregate_the_model_lacks_fails_the_step --> A step, a command, or a saga an `Effects` call starts, that
names a type the model does not hold under its name fails the step, or ends the task with a defect, rather than
reading another type's data. <!-- test: tests/stories/failures/definitions.rs::a_command_of_another_type_of_the_model_s_aggregate_name_fails_the_step --> A read of such a type, or of a
block the model does not hold, is refused with what it lacks (upstream gives a handler, a rule or a client only
the model's blocks, so its read of another does not type-check). Through `Effects` (`state`, `view`, `entries`)
it ends the policy's or the saga's task with a defect (`policy ReadsForeign ← MoneyDeposited (Account/a-1#2) died:
the model Readers has a view AccountSummary of another type`), as a send of a command the model lacks does; a
policy finds the model's own blocks. <!-- test: tests/stories/failures/reads.rs::a_policy_that_reads_what_the_model_does_not_hold_dies_of_it --> <!-- test: tests/stories/failures/reads.rs::a_policy_reads_the_model_s_own_blocks --> A
`Host`'s typed read (`state`, `version`, `events`, `view`, `entries`) answers `NotInModel`. <!-- test: tests/platform/host/reads.rs::a_read_of_a_block_the_model_does_not_hold_is_refused --> Through a `World`,
a model rule's or a query handler's, the read finds nothing, and what read it dies of it: `Verify` stops with the rule's death (`the rule
Readers.NoTwinState read what the model does not hold: the model Readers has an aggregate Account of another
type`), and the query dies (`AccountGlance died: the model Blind has no view AccountHolder`). <!-- test: tests/stories/failures/reads.rs::a_rule_that_reads_what_the_model_does_not_hold_dies_of_it --> <!-- test: tests/runs/saga_runs.rs::a_rule_that_reads_a_run_of_another_saga_of_its_name_dies --> <!-- test: tests/bank/asks.rs::a_query_whose_handler_reads_a_view_the_model_does_not_hold_dies_of_it -->

## Features

- `derive` (on by default): `#[derive(Message)]`, `#[derive(Symbolic)]`, `#[derive(Block)]` and the derives of the
  blocks that only declare, and `#[story]`.
- `prove`: the prover, module `prove`: `Prove`, a `Prover` for `Verify` that runs the domain's own code
  symbolically, with z3 (see [Proving an aggregate's rules](docs/proving-rules.md) and [the prover](prove/README.md)).
  It needs `panic = "unwind"`, the default (under `panic = "abort"` it does not compile), and a target z3 publishes
  a prebuilt library for: Linux (glibc), macOS or Windows, on x86-64 or arm64; not wasm32. Its first build
  downloads that library (about 67 MB), so docs.rs, which builds offline, does not document it.
- `wasm`: the JavaScript binding that [wasm/](wasm/README.md) builds into an npm package, which runs upstream's own
  tests against this runtime. It is not a Rust API.

## Guide

- [Stories](docs/stories.md)
- [Steps, orders and reports](docs/story-steps-orders-and-reports.md)
- [Policies, sagas, external systems](docs/policies-sagas-external-systems.md)
- [Views](docs/views.md)
- [Decisions](docs/decisions.md)
- [Projections and streams](docs/projections-and-streams.md)
- [Queries](docs/queries.md)
- [Rewrites and compactions](docs/rewrites-and-compactions.md)
- [Sealed values and the vault](docs/sealed-values-and-the-vault.md)
- [Telemetry](docs/telemetry.md)
- [Spans the runtime does not open](docs/spans-the-runtime-does-not-open.md)
- [Rules](docs/rules.md)
- [Proving an aggregate's rules](docs/proving-rules.md)
- [Models defined at run time](docs/models-defined-at-run-time.md)
- [Running a model outside a story](docs/running-a-model-outside-a-story.md)
- [Systems that are not event-sourced](docs/systems-that-are-not-event-sourced.md)
- [Verifying a driver](docs/verifying-a-driver.md)
- [Conventions](docs/conventions.md)
- [What is not ported](docs/what-is-not-ported.md)
- [Differences from upstream](docs/differences-from-upstream.md)
- [Beyond upstream](docs/beyond-upstream.md)
- [Notes](docs/notes.md)
- [Contributing: the one gate and its pre-commit hook](CONTRIBUTING.md)
