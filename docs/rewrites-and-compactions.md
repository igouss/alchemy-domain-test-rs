Up: [README.md](../README.md)

## Rewrites and compactions

A `Rewrite` transforms an instance's recorded events (e.g. redacting personal data), refolding the instance and
rebuilding every view. A `Compaction` replaces an instance's history with a roll-up (`Compaction::rollup`) and
hands replaced events to an archive (`Compacts<C>`). <!-- test: tests/platform/host/rewrites.rs::a_rewrite_changes_the_events_the_state_every_view_and_every_projection -->

- **Safety:** a rewrite is refused if the refolded state breaks an aggregate invariant; a compaction is refused
  if refolding its roll-up does not reproduce the state. Refusals change nothing. <!-- test: tests/history/rewrites/rewriting.rs::a_rewrite_that_breaks_an_invariant_fails_the_story --> <!-- test: tests/history/rewrites/compacting.rs::a_compaction_that_would_lose_state_fails_the_story -->
- **Sequence numbers** never change; a removed event leaves a gap. <!-- test: tests/history/rewrites/rewriting.rs::a_removed_event_leaves_a_gap_and_the_instance_keeps_its_version -->
- **Projections** must implement `Rewrites<S>` for every source a rewrite can touch, or building the model fails. <!-- test: tests/history/rewrites/rewriting.rs::a_projection_a_rewrite_reaches_without_a_rewrite_handler_refuses_the_story -->
- **Policies and sagas** are never notified of rewrites: their side effects already happened. <!-- test: tests/history/rewrites/books.rs::a_policy_is_not_told_of_a_rewrite_of_the_event_it_reacted_to -->
- **Idempotency:** a rewrite run is keyed by an id and executes at most once under it. <!-- test: tests/platform/host/rewrites.rs::a_rewrite_runs_once_per_id_and_changes_nothing_the_second_time -->

See `alchemy_domain_test::rewrite` rustdoc and `examples/bank` for code examples.
