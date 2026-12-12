Up: [README.md](../README.md)

## Telemetry

A story records the spans and metrics upstream's engine records (Telemetry.ts, with the spans of Kernel.ts,
Model.ts, Saga.ts, ExternalSystem.ts and Query.ts) when it is given somewhere to put them: a `Tracer` and a
`Meter` (`alchemy_domain_test::telemetry`), with `InMemory::tracer`, `InMemory::meter`, or both at once with
`InMemory::telemetry`. <!-- test: tests/platform/telemetry/flows.rs::a_commands_whole_flow_is_one_trace_with_one_correlation_id --> <!-- test: tests/platform/telemetry/runs.rs::a_tracer_alone_records_spans_and_a_meter_alone_records_metrics --> Without a tracer it records no span, and without a meter no metric. <!-- test: tests/platform/telemetry/runs.rs::a_tracer_alone_records_spans_and_a_meter_alone_records_metrics --> A model defined at run time is
given them the same way, on the `InMemory` its `DynStory` runs on. <!-- test: tests/platform/telemetry/dynamic.rs::a_model_defined_at_run_time_is_traced_as_a_typed_one --> `Verify` never records any. <!-- test: tests/platform/telemetry/runs.rs::a_verification_records_nothing -->

`Recorder` is both, in memory, for a test to read back: every span in the order it started (name, context,
parent, kind, attributes in the order first set, events, links, and whether it is open or how it ended), lookups by
name (`named`, and `one`, which says what it found when it is not exactly one), counters by their exact attributes
and histogram observations. <!-- test: tests/platform/telemetry/flows.rs::a_given_step_sends_and_decides_nothing --> <!-- test: tests/platform/telemetry/flows.rs::a_decide_span_carries_upstreams_attributes_and_an_event_per_event --> <!-- test: tests/platform/telemetry/projections.rs::a_projection_batch_links_to_the_commits_it_handles --> <!-- test: tests/platform/telemetry/sagas.rs::a_run_still_waiting_when_the_story_ends_ends_interrupted --> <!-- test: tests/platform/telemetry/runs.rs::one_says_what_it_found_when_a_name_is_not_recorded_exactly_once --> Its ids count up, as hex at OpenTelemetry's widths (32 digits a trace, 16 a span). <!-- test: tests/platform/telemetry/runs.rs::ids_count_up_as_hex_at_opentelemetrys_widths -->

```rust
# use alchemy_domain_test::model::DefinitionError;
# use alchemy_domain_test::prelude::*;
# use alchemy_domain_test::telemetry::{DomainAttribute, Recorder};
# use bank_domain::{Account, AccountEvent, CurrentActor, DepositMoney, DepositRejection, bank};
# #[story]
# fn main() -> Result<(), DefinitionError> {
let recorder = Recorder::new();
Story::new()
    .given(&Account::at("a-1"), [AccountEvent::AccountOpened { customer_id: "sam", owner: "sam", tax_id: "tax-sam" }])
    .provide(CurrentActor::Customer("sam"))
    .when(DepositMoney { account_id: "a-1", amount: 20_000 })
    .rejected(DepositRejection::TooLarge { max: 10_000 })
    .check_on(&InMemory::new(bank()?).telemetry(recorder.clone()));

let decide = recorder.one("Domain.decide Account.DepositMoney").unwrap();
assert_eq!(decide.attribute(DomainAttribute::Outcome), Some(&"TooLarge"));
# Ok(())
# }
```

| Span | Kind | Parent and links | Attributes |
| --- | --- | --- | --- |
| `Domain.send A.C` / `Domain.send D` | client | the span it is sent from (for a story's `when`: the span the story runs in, if any) | `domain.aggregate`, `domain.id` (or `domain.decision`), `domain.command_id`, `domain.correlation_id`, `domain.outcome` | <!-- test: tests/platform/telemetry/flows.rs::a_commands_whole_flow_is_one_trace_with_one_correlation_id --> <!-- test: tests/platform/telemetry/flows.rs::a_decide_span_carries_upstreams_attributes_and_an_event_per_event --> <!-- test: tests/platform/telemetry/queries.rs::a_story_run_in_a_span_continues_it_in_what_its_steps_start --> <!-- test: tests/platform/telemetry/decisions.rs::a_decision_is_sent_and_decided_under_its_name -->
| `Domain.decide A.C` / `Domain.decide D` | server | its send; a scheduled command's links to the schedule span instead | `domain.aggregate`, `domain.command`, `domain.id`, `domain.stream` (or `domain.decision`, `domain.command`), `domain.command_id`, `domain.correlation_id`, `domain.outcome`; accepted: `domain.events`, and on an instance `domain.version` and an event per event (its tag, with `domain.seq`) | <!-- test: tests/platform/telemetry/flows.rs::a_decide_span_carries_upstreams_attributes_and_an_event_per_event --> <!-- test: tests/platform/telemetry/schedules.rs::a_scheduled_command_links_to_its_cause_instead_of_continuing_its_trace --> <!-- test: tests/platform/telemetry/decisions.rs::a_decision_is_sent_and_decided_under_its_name -->
| `Domain.schedule A.C` / `Domain.unschedule A` | client | the span it is scheduled from | `domain.aggregate`, `domain.command_id`, `domain.correlation_id` / `domain.aggregate`, `domain.id`, `domain.command_id` | <!-- test: tests/platform/telemetry/schedules.rs::a_scheduled_command_links_to_its_cause_instead_of_continuing_its_trace --> <!-- test: tests/platform/telemetry/schedules.rs::an_unschedule_is_the_policys_child -->
| `Domain.policy P` | consumer | the commit's decide span; one per event and key, its routes inside <!-- test: tests/platform/telemetry/flows.rs::a_commands_whole_flow_is_one_trace_with_one_correlation_id --> <!-- test: tests/platform/telemetry/flows.rs::a_policy_and_the_call_it_makes_carry_upstreams_attributes --> <!-- test: tests/platform/telemetry/dynamic.rs::a_commit_of_two_events_a_policy_takes_gives_a_policy_span_per_event_under_its_decide --> | `domain.policy`, `domain.key`, `domain.source`, `domain.seq`, `domain.event`, `domain.command_id`, `domain.correlation_id` |
| `Domain.view V` | consumer | the commit's decide span; history is not traced, nor any fold on a `Host` built with `trace_views(false)` (upstream's `telemetry: { views: false }`) | `domain.view`, `domain.key`, `domain.batch`, and the policy's delivery attributes | <!-- test: tests/platform/telemetry/projections.rs::a_view_fold_continues_the_commits_trace --> <!-- test: tests/platform/telemetry/projections.rs::a_host_may_leave_out_the_view_folds --> <!-- test: tests/platform/telemetry/flows.rs::a_given_step_sends_and_decides_nothing -->
| `Domain.projection P` | consumer | a root, linked to each input's decide span, the link with `domain.correlation_id`, `domain.stream`, `domain.seq` | `domain.projection`, `domain.key`, `domain.batch`, `domain.correlation_id`, `domain.correlation_ids` | <!-- test: tests/platform/telemetry/projections.rs::a_projection_batch_links_to_the_commits_it_handles --> <!-- test: tests/platform/telemetry/projections.rs::a_single_flow_batch_keeps_its_correlation_id_and_lists_it -->
| `Domain.saga S` | consumer | a root, linked to the span that started the run (for a story's `start`: the span the story runs in, if any) | `domain.saga`, `domain.key`, `domain.correlation_id` | <!-- test: tests/platform/telemetry/sagas.rs::a_saga_run_starts_its_own_trace_linked_to_the_policy_that_started_it --> <!-- test: tests/platform/telemetry/sagas.rs::a_saga_run_a_story_starts_in_a_span_links_to_it -->
| `Domain.external S.op` | client | the policy's or the run's span | `domain.system`, `domain.operation` | <!-- test: tests/platform/telemetry/flows.rs::a_commands_whole_flow_is_one_trace_with_one_correlation_id --> <!-- test: tests/platform/telemetry/defects.rs::a_run_that_dies_ends_as_a_defect_and_counts_it --> <!-- test: tests/platform/telemetry/flows.rs::a_policy_and_the_call_it_makes_carry_upstreams_attributes -->
| `Domain.query Q` | internal | the span the story runs in, else a root | `domain.query`, `domain.outcome`, and a page's `domain.query.rows` | <!-- test: tests/platform/telemetry/queries.rs::a_query_span_records_only_what_its_handler_annotates --> <!-- test: tests/platform/telemetry/queries.rs::a_story_run_in_a_span_continues_it_in_what_its_steps_start -->
| `Domain.validate R` | internal | the span the read is made in (a story's `read` / `peek`, a `Host` caller's), else a root; only a view or a stream with a validator has one | `domain.read`, `domain.mode` (`get`, `list`) | <!-- test: tests/platform/telemetry/reads.rs::a_validator_judges_each_read_in_a_span_that_continues_the_read --> <!-- test: tests/platform/telemetry/reads.rs::a_list_of_a_stream_is_judged_in_the_mode_list_and_an_unguarded_read_is_not_traced --> <!-- test: tests/platform/telemetry/reads.rs::a_callers_read_continues_the_span_it_is_made_in_else_is_a_root -->
| `Domain.rewrite A.R` / `Domain.compact A.C` | client | the span it runs in | `domain.aggregate`, `domain.id`, a rewrite's `domain.rewrite_id` | <!-- test: tests/platform/telemetry/revisions.rs::a_rewrite_is_a_client_span_naming_its_run --> <!-- test: tests/platform/telemetry/revisions.rs::a_compaction_archives_in_a_span_of_its_own_and_commits_history --> <!-- test: tests/platform/telemetry/revisions.rs::a_rewrite_and_a_compaction_in_a_story_run_in_a_span_continue_it -->
| `Domain.compaction C` | internal | its compact span, around `archive` | `domain.aggregate`, `domain.id`, `domain.events` (how many it archives) | <!-- test: tests/platform/telemetry/revisions.rs::a_compaction_archives_in_a_span_of_its_own_and_commits_history -->

- A command's rejection is its outcome: `domain.outcome` is the rejection's tag and both spans end as a success. <!-- test: tests/platform/telemetry/flows.rs::a_rejection_is_an_outcome_not_an_error -->
  A defect ends a span as one, a saga's rejection and a refused call as a failure, and whatever is still open when
  a run ends (a saga run waiting for a signal, a call nobody answered) as interrupted: every span ends. <!-- test: tests/platform/telemetry/defects.rs::a_run_that_dies_ends_as_a_defect_and_counts_it --> <!-- test: tests/platform/telemetry/sagas.rs::a_run_still_waiting_when_the_story_ends_ends_interrupted --> <!-- test: tests/platform/telemetry/defects.rs::a_policy_run_left_on_an_unanswered_call_when_the_story_ends_is_not_counted -->
- The **correlation id** names a flow. A story's command's is its own id (`story:2`); what a policy sends or
  schedules in reaction keeps its trigger's, a saga run takes its starter's (or its key, started by a story), and
  what its steps send keep it, as does a scheduled command. <!-- test: tests/platform/telemetry/flows.rs::a_commands_whole_flow_is_one_trace_with_one_correlation_id --> <!-- test: tests/platform/telemetry/schedules.rs::a_scheduled_command_links_to_its_cause_instead_of_continuing_its_trace --> <!-- test: tests/platform/telemetry/sagas.rs::a_saga_run_starts_its_own_trace_linked_to_the_policy_that_started_it --> <!-- test: tests/platform/telemetry/sagas.rs::a_saga_run_a_story_starts_is_its_own_flow --> Events carry it in their `Envelope`
  (`correlation_id`); history and a compaction's roll-up are flows of their own, named after their command id. <!-- test: tests/runs/envelopes.rs::a_trigger_and_a_fold_carry_the_command_and_the_flow_of_their_event --> <!-- test: tests/runs/envelopes.rs::history_is_a_flow_of_its_own --> <!-- test: tests/runs/envelopes.rs::a_compactions_roll_up_is_a_flow_named_after_its_command_id -->
- What happens now continues the trace (a policy's reaction is the decide span's child); what runs later starts
  its own and links to its cause: a scheduled command's decide (with no send: upstream's timer commits it on the
  server), a saga run, a projection batch. <!-- test: tests/platform/telemetry/flows.rs::a_commands_whole_flow_is_one_trace_with_one_correlation_id --> <!-- test: tests/platform/telemetry/schedules.rs::a_scheduled_command_links_to_its_cause_instead_of_continuing_its_trace --> <!-- test: tests/platform/telemetry/schedules.rs::a_scheduled_command_falls_due_with_no_send --> <!-- test: tests/platform/telemetry/sagas.rs::a_saga_run_starts_its_own_trace_linked_to_the_policy_that_started_it --> <!-- test: tests/platform/telemetry/projections.rs::a_projection_batch_links_to_the_commits_it_handles -->
- A handler annotates the span it runs in with `cx.annotate(key, value)` in `decide`, `Effects::annotate` in a
  policy or a saga, `Ask::annotate` in a query, and reads its context with `span()`. <!-- test: tests/platform/telemetry/flows.rs::records_only_what_a_handler_annotates_on_the_engines_span --> <!-- test: tests/platform/telemetry/queries.rs::a_query_span_records_only_what_its_handler_annotates --> <!-- test: tests/platform/telemetry/dynamic.rs::what_a_policy_annotates_is_recorded_on_its_span --> <!-- test: tests/platform/telemetry/dynamic.rs::what_a_handler_sends_in_a_span_of_its_own_continues_that_span --> Nothing else from a payload is
  recorded, but how a span ends: a saga run's rejection, a refused call's error and a query's rejection end their
  span as a failure with the value printed (`Failure("Debit(InsufficientFunds { balance: 100, requested: 600 })")`),
  as upstream's span keeps the `Exit` it ends with. <!-- test: tests/platform/telemetry/flows.rs::records_only_what_a_handler_annotates_on_the_engines_span --> <!-- test: tests/platform/telemetry/sagas.rs::a_refused_run_counts_its_rejection --> <!-- test: tests/platform/telemetry/defects.rs::a_failed_call_ends_its_span_as_a_failure_and_counts_failed --> <!-- test: tests/platform/telemetry/queries.rs::counts_queries_by_outcome --> A value is read only when a tracer records it, so a proof's
  symbolic values never are. <!-- test: prove/tests/account_proof.rs::the_account_is_proved_as_far_as_it_holds --> <!-- test: tests/platform/telemetry/flows.rs::records_only_what_a_handler_annotates_on_the_engines_span -->
- A tracer that does not record a span answers `None` from `Tracer::start`: the runtime then has no span there,
  as with no tracer (nothing annotates or ends it, and what it would have parented starts a trace of its own). <!-- test: tests/platform/telemetry/flows.rs::a_span_a_tracer_does_not_record_leaves_what_it_would_have_parented_a_root -->
- Metrics, by upstream's names and attributes: `domain.commands` (aggregate, command, outcome),
  `domain.command.duration` (aggregate, command; 0 on a story's clock, which stands still while a command is
  decided), `domain.events` (aggregate, event), `domain.runs` (kind, consumer, outcome: `ok` or `failed`, a
  saga's rejection tag; an interrupted saga run counts `ok`, as upstream's `outcomeOf` finds no failure in it, and
  its span ends interrupted <!-- test: tests/platform/telemetry/defects.rs::an_interrupted_run_ends_its_span_interrupted_and_counts_ok -->), `domain.lag` (kind, consumer), `domain.projection.batch_size` (consumer),
  `domain.queries` (query, outcome) and `domain.external.calls` (system, operation, outcome). <!-- test: tests/platform/telemetry/projections.rs::a_projection_batch_links_to_the_commits_it_handles --> <!-- test: tests/platform/telemetry/queries.rs::counts_queries_by_outcome --> <!-- test: tests/platform/telemetry/flows.rs::counts_commands_by_outcome --> <!-- test: tests/platform/telemetry/defects.rs::a_failed_call_ends_its_span_as_a_failure_and_counts_failed -->
- **Every run is recorded.** A story runs once per order of its concurrent work that can matter (see "Steps, orders and reports"),
  and each run records its own traces: a `Recorder` holds them all. <!-- test: tests/platform/telemetry/runs.rs::every_run_of_a_story_is_recorded_in_traces_of_its_own --> A story with one order runs once, as
  upstream's does (tests/platform/telemetry/runs.rs). <!-- test: tests/platform/telemetry/runs.rs::a_story_with_one_order_runs_once -->

Spans a handler, a story or a block's own implementation opens, and how the runtime continues them, are in [Spans the runtime does not open](spans-the-runtime-does-not-open.md).
