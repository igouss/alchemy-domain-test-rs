Up: [README.md](../README.md)

## Conventions

How to lay out a domain crate. The example domain follows them: `examples/bank` (the `bank-domain` crate) and
`examples/people` (`people-domain`), which the tests in `tests/` and `prove/tests/` run, and so does the service
that is not event-sourced, `examples/todo` (`todo-service`), with its commands and queries and no other block.

- One block per file, named `<noun>_<kind>.rs`: `account_aggregate.rs`, `deposit_money_command.rs`. The kinds are
  `_aggregate`, `_command`, `_decision`, `_view`, `_projection`, `_stream`, `_query`, `_policy`, `_saga`,
  `_rewrite`, `_compaction`, `_external` and `_model`, plus `_context` and `_rejection`, and `_driver` for the
  function that runs a system behind a driver (`todo_driver.rs`).
  The kind is in the file name only: the type is `DepositMoney`, not `DepositMoneyCommand`. Plain values
  (`balance.rs`, `address.rs`) and helpers (`ledger_store.rs`) keep plain names.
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
  The model and the request context (`bank_model.rs`, `current_actor_context.rs`) sit at the crate root, and the
  crate's `lib.rs` only declares and re-exports, as a `mod.rs` does. Each domain crate declares the request
  context its handlers read (`people-domain` has its own `CurrentActor`): it depends on no other domain crate.
- The domain crate depends only on this crate and `std`. Async runtimes, HTTP, databases and payment providers
  belong to the server crate.
- One domain crate per model (bounded context). A second model is a second domain crate in the workspace; one
  server can host several.

