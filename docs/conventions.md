Up: [README.md](../README.md)

## Conventions

Recommended layout for a domain crate, demonstrated in `examples/bank`, `examples/people`, and `examples/todo`:

- **File naming:** one block per file named `<noun>_<kind>.rs` (`_aggregate`, `_command`, `_decision`, `_view`,
  `_projection`, `_stream`, `_query`, `_policy`, `_saga`, `_rewrite`, `_compaction`, `_external`, `_model`,
  `_context`, `_rejection`, `_app`), keeping the type name plain (`DepositMoney`, not `DepositMoneyCommand`).
- **Grouping:** an aggregate file holds the aggregate, state, event enum, and rules; a command file holds the
  command, `Handles`/`Replies` impls, and command-local rejections/replies; folders represent subdomains and
  `mod.rs` / `lib.rs` only re-export.
- **Messages:** derive `Clone, Debug, PartialEq, Message` (add `#[message(transparent)]` on newtypes like `Cents`,
  and `#[message(tag = "...")]` when stripping a repeated prefix from enum variants). <!-- test: tests/stories/messages.rs::a_message_is_written_as_the_code_that_builds_it --> <!-- test: tests/stories/messages.rs::a_tag_given_apart_from_the_name_is_the_tag_and_variants_name_the_variant -->
- **Blocks & factories:** blocks are unit types (`pub struct Account;`). Blocks referenced by other code (sagas,
  queries, compactions) separate their unit declaration from their per-run handler factory; infrastructure adapters
  live in the server crate. <!-- test: tests/verification/decisions/definition.rs::a_command_has_one_decider -->
- **Dependencies:** keep each domain crate (one per bounded context) depending only on `alchemy-domain-test` and
  `std`; async runtimes, databases, and HTTP clients live in the server crate. `check_on(&driver)` runs
  synchronously on the calling thread, while `run_on(&driver).await` runs on your async executor when an adapter
  needs one. <!-- test: tests/stories/story/real_calls.rs::a_real_call_answered_from_another_thread_runs_on_the_thread_that_checks_the_story --> <!-- test: tests/stories/specs/drivers.rs::an_app_that_awaits_drives_the_same_system_the_same_way -->
