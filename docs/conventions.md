Up: [README.md](../README.md)

## Conventions

How to lay out a domain crate. The example domain follows them: `examples/bank` (the `bank-domain` crate) and
`examples/people` (`people-domain`), which the tests in `tests/` and `prove/tests/` run, and so does the service
that is not event-sourced, `examples/todo` (`todo-service`), with its commands and queries and no other block.

- One block per file, named `<noun>_<kind>.rs`: `account_aggregate.rs`, `deposit_money_command.rs`. The kinds are
  `_aggregate`, `_command`, `_decision`, `_view`, `_projection`, `_stream`, `_query`, `_policy`, `_saga`,
  `_rewrite`, `_compaction`, `_external` and `_model`, plus `_context` and `_rejection`, and `_app` for an
  application driven through its ports, with its configuration (`todo_app.rs`).
  The kind is in the file name only: the type is `DepositMoney`, not `DepositMoneyCommand`. Plain values
  (`balance.rs`, `address.rs`) and helpers (`ledger_store.rs`) keep plain names.
- An aggregate file holds the aggregate, its state, its event enum and its rules. Events are one enum per
  aggregate, so they live there and not with the command that records them. An event is tagged with its
  variant's name; where every variant would repeat the enum's name (`TrialEvent::TrialStarted`), the variants
  drop it and keep the name as their tag: `#[message(tag = "TrialStarted")] Started`. <!-- test: tests/stories/messages.rs::an_enum_is_tagged_with_its_variant --> <!-- test: tests/stories/messages.rs::a_tag_given_apart_from_the_name_is_the_tag_and_variants_name_the_variant -->
- Every block is named once, by its type. A block that only declares (a command, a query, a view, a projection, a
  stream, a policy, a saga, a signal) is declared with its derive, which names it and says only what differs from
  the defaults: `#[derive(Command)] #[command(rejection = DepositRejection, reply = Balance)]`,
  `#[derive(Policy)] #[policy(sources(Account))]`. A block whose trait holds its logic (an aggregate, a rewrite, a
  compaction) derives `Block`, its name, and implements its trait. `name = ".."` (`#[block(name = "..")]`) keeps
  a stored name apart from the Rust name. <!-- test: tests/stories/failures/definitions.rs::a_view_s_source_is_the_model_s_block_of_its_type --> A decision is named after its command. <!-- test: tests/verification/decisions/definition.rs::a_command_has_one_decider -->
- A command file holds the command, its `Handles` impl, and the rejections and reply only it returns. A rejection
  or reply several commands share gets its own file.
- An external file holds the operations of one system (`fraud_check_external.rs`), with their outputs and errors.
  A saga file holds the saga, its input, its rejection and the signals it waits on.
- A block's implementation sits in its file (`impl Reacts<Transfer> for TransferExecution` in `transfer_execution_policy.rs`),
  unless it touches infrastructure. The adapter of an operation lives in the server crate.
- A block is named by its value wherever a call names it, so a block is a unit type (`pub struct Account;`):
  registering it (`.aggregate(Account)`, `.view(LargeMovements)`, `.stream(AccountCard.validated_by(|_| AccountCard))`,
  `.decision(TransferMoney)`, `.relation("Name", (Member, Seat), rule!(..))`), a story's steps, `Effects`
  (`cx.start(ExecuteTransfer, key, input)`, `cx.view(AccountSummary, key)`, `cx.wait(Approval)`), `World`,
  `Host`, `Probe`, `Verify::probe(TodoCounts, ())`, `writes.append(AccountCard, event)` and `Prove::new(Account)`.
  Three things are named by type instead: what a block's declaration relates it to, read once from its type
  (`type Commands = (..)`, `#[view(sources(Account))]`, `#[projection(writes(AccountCard))]`,
  `#[query(waits(projection = Ledger))]`, an app's `Commands` and `Queries`); a message whose value is its input (a
  command, an operation, a rewrite) where the call is given none (`.rewrite::<ForgetOwner>()`,
  `.stub::<Score>()`, `.succeed::<Score>(..)`); and services (`step.get::<CurrentActor>()`,
  `.resource::<LedgerStore>(..)`).
- What a block keeps per run (a store, a lease, an outbox) is held by a value each run builds with the factory
  it was registered with, over the run's `Resources`. A block that something names (a saga, a compaction, a
  query) is declared apart from that value, as upstream's `make` is apart from its `toLayer`: its
  implementation is another type (`Executes<S>`, `Compacts<C>`, `Answers<Q>`), registered with the declaration,
  `.saga(ExecuteTransfer, make)`. A block nothing names by value (a policy, a projection) is its own
  implementation, registered with its factory alone, `.policy(make)`, `.projection(make)`. A declaration that
  holds nothing may implement itself: `.saga(ExecuteTransfer, |_| ExecuteTransfer)`.
- Folders are subdomains (`account/`, `transfer/`). A folder's `mod.rs` only declares its files and re-exports
  them (`pub use deposit_money_command::*;`), so a block is `account::DepositMoney` whatever file it is in.
  The model and the request context (`bank_model.rs`, `current_actor_context.rs`) sit at the crate root, and the
  crate's `lib.rs` only declares and re-exports, as a `mod.rs` does. Each domain crate declares the request
  context its handlers read (`people-domain` has its own `CurrentActor`): it depends on no other domain crate.
- The domain crate depends only on this crate and `std`. Async runtimes, HTTP, databases and payment providers
  belong to the server crate.
- One domain crate per model (bounded context). A second model is a second domain crate in the workspace; one
  server can host several.

