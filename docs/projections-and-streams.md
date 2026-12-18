Up: [README.md](../README.md)

## Projections and streams

A `Projection` consumes events into a store it owns or into a `Stream`. It receives inputs in order per key as
events commit (history included), adds no concurrent interleavings to a story, and fails the story on `Err`. <!-- test: tests/bank/projections.rs::history_reaches_projections --> <!-- test: tests/runs/conflicts.rs::a_projection_whose_inputs_meet_on_one_key_adds_no_order --> <!-- test: tests/bank/projection_failures.rs::a_failing_projection_fails_the_story -->
`ON` filters inputs by event tag, and rewrites reach a projection only through the variants `ON` names. <!-- test: tests/stories/tags.rs::a_projection_and_a_rewrite_reach_the_variants_they_name_by_their_tags --> <!-- test: tests/history/rewrites/rewriting.rs::a_projection_given_none_of_the_variants_a_rewrite_changes_need_not_follow_it -->
Because upstream runs projections at least once, writes should be idempotent; stories deliver each input once. <!-- test: tests/bank/projections.rs::appends_to_a_stream_once_per_input -->

A `Stream` is a keyed, append-only log with a single writer (`DefinitionError` on two writers or an unregistered
stream). Both `project` and `rewrite` handlers may append or replace entries for the current input. <!-- test: tests/history/rewrites/stream_writes.rs::a_write_handler_replaces_what_it_appended_for_its_input --> <!-- test: tests/history/rewrites/stream_writes.rs::a_rewrite_handler_appends_after_every_entry --> <!-- test: tests/bank/projection_failures.rs::refuses_a_model_whose_projections_and_streams_are_not_well_defined -->

### Batches

A batched projection receives up to `size` inputs per key, calling `Batches::flush` once per contiguous run of
one kind (mixing normal inputs and rewrite revisions splits into separate runs). <!-- test: tests/runs/batches.rs::a_commands_events_are_one_batch_split_by_its_size --> <!-- test: tests/runs/batches.rs::a_rewrite_hands_its_rows_over_a_run_of_one_kind_at_a_time --> <!-- test: tests/runs/batches.rs::inputs_of_two_sources_keep_their_order_in_one_batch -->
Batches flush by the end of each story step, host commit, or before any stream read, query, rewrite, compaction,
or clock move (upstream's timed `wait` is [planned](not-ported-planned.md)). <!-- test: tests/runs/batches.rs::nothing_is_held_past_the_step_that_gave_it --> <!-- test: tests/runs/batches.rs::a_host_never_holds_a_batch --> <!-- test: tests/runs/batches.rs::a_policy_that_reads_a_stream_reads_what_is_held_written --> <!-- test: tests/runs/batches.rs::a_rewrite_hands_over_what_is_held_first -->
A failing `flush` fails the run, discards that run's stream writes, and rebuilds the projection from its factory. <!-- test: tests/runs/batches.rs::a_failing_flush_fails_the_story --> <!-- test: tests/runs/batches.rs::a_run_that_failed_writes_none_of_its_stream_entries --> <!-- test: tests/runs/batches.rs::a_projection_whose_batch_failed_is_built_afresh -->

### Isolation per run

A `Model` stores factories, not instances. Every story interleaving and `Verify` trace builds its policies,
projections, queries, sagas, and compactions over a fresh `Resources` (`r.shared::<T>()`), so runs never leak
state into each other. <!-- test: tests/runs/fresh_runs.rs::each_order_a_story_explores_writes_a_store_of_its_own --> <!-- test: tests/runs/fresh_runs.rs::each_sequence_verify_runs_writes_a_store_of_its_own --> <!-- test: tests/runs/fresh_runs.rs::a_resource_that_fails_its_check_fails_the_step --> <!-- test: tests/runs/fresh_runs.rs::a_policy_is_built_afresh_for_each_run_and_never_to_declare_it -->

See `alchemy_domain_test::projection`, `alchemy_domain_test::stream`, and `examples/bank` for code examples.
