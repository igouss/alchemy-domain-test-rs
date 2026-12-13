Up: [README.md](../README.md)

## Conventions

How to lay out a domain crate. The example domains follow them: `examples/bank` (`bank-domain`) and
`examples/people` (`people-domain`), which the tests in `tests/` run, and the service that is not event-sourced,
`examples/todo` (`todo-service`).

- One block per file, named `<noun>_<kind>.rs`: `account_aggregate.rs`, `deposit_money_command.rs`, with the kinds
  `_aggregate`, `_command`, `_decision`, `_view`, `_projection`, `_stream`, `_query`, `_policy`, `_saga`,
  `_rewrite`, `_compaction`, `_external`, `_model`, `_context`, `_rejection`, and `_app` for an application
  driven through its ports. The kind is in the file name only: the type is `DepositMoney`, not
  `DepositMoneyCommand`. Plain values (`balance.rs`) and helpers (`ledger_store.rs`) keep plain names.
- Messages (events, commands, states, rejections, replies) derive `Clone, Debug, PartialEq, Message`: a story
  compares them with `==`, prints them as the code that builds them, and names them by their tag. A plain value
  that wraps one field (`Cents`) adds `#[message(transparent)]`, and prints as the value it wraps. <!-- test: tests/stories/messages.rs::a_message_is_written_as_the_code_that_builds_it -->
- An aggregate file holds the aggregate, its state, its event enum and its rules: events are one enum per
  aggregate, so they live there and not with the command that records them. Where every variant would repeat the
  enum's name (`TrialEvent::TrialStarted`), the variants drop it and keep it as their tag:
  `#[message(tag = "TrialStarted")] Started`. <!-- test: tests/stories/messages.rs::a_tag_given_apart_from_the_name_is_the_tag_and_variants_name_the_variant -->
- A command file holds the command, its `Handles` impl (and `Replies` impl, for a reply), and the rejections and reply only it returns; one several
  commands share gets its own file. An external file holds the operations of one system with their outputs and
  errors; a saga file the saga, its input, its rejection and the signals it waits on. A decision is named after
  its command. <!-- test: tests/verification/decisions/definition.rs::a_command_has_one_decider -->
- A block is a unit type (`pub struct Account;`), named once, by its type, so every call names it by value:
  `.aggregate(Account)`, `cx.view(AccountSummary, key)`, `Prove::new(Account)`. What it keeps per run (a store, a
  lease) is held by a value the factory it was registered with builds for each run. A block something names (a
  saga, a compaction, a query) is declared apart from that value, as upstream's `make` is apart from its
  `toLayer`: `.saga(ExecuteTransfer, make)`.
- A block's implementation sits in its file, unless it touches infrastructure: the adapter of an operation lives in
  the server crate.
- Folders are subdomains (`account/`, `transfer/`). A `mod.rs`, and the crate's `lib.rs`, only declare their
  files and re-export them (`pub use deposit_money_command::*;`), so a block is `account::DepositMoney` whatever
  file it is in. The model and the request context sit at the crate root.
- The domain crate depends only on this crate and `std`, and on no other domain crate: each declares the request
  context its handlers read. Async runtimes, HTTP, databases and payment providers belong to the server crate. The
  runtime is single-threaded and needs no executor: `check_on(&driver)` runs on the calling thread, and
  `story.run_on(&driver).await` runs under an executor of your own when an adapter needs its reactor. <!-- test: tests/stories/story/real_calls.rs::a_real_call_answered_from_another_thread_runs_on_the_thread_that_checks_the_story --> <!-- test: tests/stories/specs/drivers.rs::an_app_that_awaits_drives_the_same_system_the_same_way -->
- One domain crate per model (bounded context). One server can host several.
