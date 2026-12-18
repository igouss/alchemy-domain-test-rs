Up: [README.md](../README.md)

## Telemetry

When given a `Tracer` and/or `Meter` (such as the in-memory `Recorder`), a story or host emits spans and metrics
using upstream's names and attributes. Without them nothing is recorded; `Verify` never records. <!-- test: tests/platform/telemetry/runs.rs::a_tracer_alone_records_spans_and_a_meter_alone_records_metrics --> <!-- test: tests/platform/telemetry/runs.rs::a_verification_records_nothing -->

- **One correlation id per flow:** commands start a flow; policy reactions inherit their trigger's correlation id,
  saga runs inherit their starter's, and events carry it in `Envelope`. <!-- test: tests/platform/telemetry/flows.rs::a_commands_whole_flow_is_one_trace_with_one_correlation_id -->
- **Parent vs link:** synchronous policy reactions are children of the decide span; scheduled commands, saga runs,
  and projection batches start new traces linked to their cause. <!-- test: tests/platform/telemetry/schedules.rs::a_scheduled_command_links_to_its_cause_instead_of_continuing_its_trace --> <!-- test: tests/platform/telemetry/sagas.rs::a_saga_run_starts_its_own_trace_linked_to_the_policy_that_started_it -->
- **Projection batches** emit one span with `domain.batch`, per-input links, and `domain.correlation_ids`
  (`domain.correlation_id` when all inputs share one flow). <!-- test: tests/runs/batches.rs::a_batch_of_two_flows_names_both_and_links_each_row -->
- **Outcomes:** rejections are recorded on `domain.outcome` as a successful span (not an error); defects fail the
  span; spans still open at run end close as interrupted. <!-- test: tests/platform/telemetry/flows.rs::a_rejection_is_an_outcome_not_an_error -->
- **Explicit annotations:** payloads are not logged automatically — only what a handler passes to `cx.annotate`. <!-- test: tests/platform/telemetry/flows.rs::records_only_what_a_handler_annotates_on_the_engines_span -->
- **Per-order recording:** every conflicting interleaving a story explores records its own traces. <!-- test: tests/platform/telemetry/runs.rs::every_run_of_a_story_is_recorded_in_traces_of_its_own -->
- **External spans:** use `InMemory::continuing(context)` to nest a story under a test span, and
  `Effects::in_span(context)` to nest handler work under a custom span. <!-- test: tests/platform/telemetry/queries.rs::a_story_run_in_a_span_continues_it_in_what_its_steps_start --> <!-- test: tests/platform/telemetry/sagas.rs::a_saga_run_a_story_starts_in_a_span_links_to_it --> <!-- test: src/dynamic/binding/tests/telemetry/mod.rs::what_a_handler_sends_in_a_span_of_its_own_continues_that_span -->

See `alchemy_domain_test::telemetry` rustdoc for types and examples.
