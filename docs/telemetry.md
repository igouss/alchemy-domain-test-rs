Up: [README.md](../README.md)

## Telemetry

A story records spans and metrics, by upstream's names and attributes (Telemetry.ts), when it is given
somewhere to put them: a `Tracer` and a `Meter` (module `telemetry`). Without them it
records nothing, and `Verify` never records. `Recorder` is both, in memory, for a test to read back: <!-- test: tests/platform/telemetry/runs.rs::a_tracer_alone_records_spans_and_a_meter_alone_records_metrics --> <!-- test: tests/platform/telemetry/runs.rs::a_verification_records_nothing -->

```rust
# use alchemy_domain_test::DefinitionError;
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

How the spans fit together:

- **A flow is one correlation id.** A story's command starts a flow; what a policy sends in reaction keeps its
  trigger's, and a saga run takes its starter's. Events carry it in their `Envelope`, so a handler can tell
  which flow it is in. <!-- test: tests/platform/telemetry/flows.rs::a_commands_whole_flow_is_one_trace_with_one_correlation_id -->
- **What happens now continues the trace; what runs later links to its cause.** A policy's reaction is a child of
  the decide span; a scheduled command, a saga run and a projection batch start traces of their own, linked to
  what caused them. <!-- test: tests/platform/telemetry/schedules.rs::a_scheduled_command_links_to_its_cause_instead_of_continuing_its_trace --> <!-- test: tests/platform/telemetry/sagas.rs::a_saga_run_starts_its_own_trace_linked_to_the_policy_that_started_it -->
- **A rejection is an outcome, not an error.** `domain.outcome` is the rejection's tag and the span ends as a
  success; a defect ends it as one, and every span still open when a run ends ends interrupted. <!-- test: tests/platform/telemetry/flows.rs::a_rejection_is_an_outcome_not_an_error -->
- **Only what a handler annotates is recorded** of a payload (`cx.annotate`), so a proof's symbolic values never
  are. <!-- test: tests/platform/telemetry/flows.rs::records_only_what_a_handler_annotates_on_the_engines_span -->
- **Every run is recorded.** A story runs once per order of its concurrent work that can matter (see
  [Stories](stories.md)), and each run records its own traces. <!-- test: tests/platform/telemetry/runs.rs::every_run_of_a_story_is_recorded_in_traces_of_its_own -->

Spans a handler, a story or a block's own implementation opens, and how the runtime continues them, are in
[Spans the runtime does not open](spans-the-runtime-does-not-open.md).
