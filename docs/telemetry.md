Up: [README.md](../README.md)

## Telemetry

A story records the spans and metrics upstream's engine records (Telemetry.ts, with the spans of Kernel.ts,
Model.ts, Saga.ts, ExternalSystem.ts and Query.ts) when it is given somewhere to put them: a `Tracer` and a
`Meter` (`alchemy_domain_test::telemetry`), with `InMemory::tracer`, `InMemory::meter`, or both at once with
`InMemory::telemetry`. Without them it records nothing and builds no attribute. A model defined at run time is
given them the same way: its story is a `Story`. `Verify` never records any. <!-- test: tests/platform/telemetry/runs.rs::a_verification_records_nothing -->

`Recorder` is both, in memory, for a test to read back: every span in the order it started (name, context,
parent, kind, attributes in the order first set, events, links, and whether it is open or how it ended), lookups by
name (`named`, and `one`, which says what it found when it is not exactly one), counters by their exact attributes
and histogram observations. Its ids count up, as hex at OpenTelemetry's widths (32 digits a trace, 16 a span).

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
| `Domain.send A.C` / `Domain.send D` | client | the span it is sent from (for a story's `when`: the span the story runs in, if any) | `domain.aggregate`, `domain.id` (or `domain.decision`), `domain.command_id`, `domain.correlation_id`, `domain.outcome` |
| `Domain.decide A.C` / `Domain.decide D` | server | its send; a scheduled command's links to the schedule span instead | `domain.aggregate`, `domain.command`, `domain.id`, `domain.stream` (or `domain.decision`, `domain.command`), `domain.command_id`, `domain.correlation_id`, `domain.outcome`; accepted: `domain.events`, and on an instance `domain.version` and an event per event (its tag, with `domain.seq`) |
| `Domain.schedule A.C` / `Domain.unschedule A` | client | the span it is scheduled from | `domain.aggregate`, `domain.command_id`, `domain.correlation_id` / `domain.aggregate`, `domain.id`, `domain.command_id` |
| `Domain.policy P` | consumer | the commit's decide span; one per event and key, its routes inside | `domain.policy`, `domain.key`, `domain.source`, `domain.seq`, `domain.event`, `domain.command_id`, `domain.correlation_id` |
| `Domain.view V` | consumer | the commit's decide span; history is not traced, nor any fold on a `Host` built with `trace_views(false)` (upstream's `telemetry: { views: false }`) | `domain.view`, `domain.key`, `domain.batch`, and the policy's delivery attributes |
| `Domain.projection P` | consumer | a root, linked to each input's decide span, the link with `domain.correlation_id`, `domain.stream`, `domain.seq` | `domain.projection`, `domain.key`, `domain.batch`, `domain.correlation_id`, `domain.correlation_ids` |
| `Domain.saga S` | consumer | a root, linked to the span that started the run (for a story's `start`: the span the story runs in, if any) | `domain.saga`, `domain.key`, `domain.correlation_id` |
| `Domain.external S.op` | client | the policy's or the run's span | `domain.system`, `domain.operation` |
| `Domain.query Q` | internal | the span the story runs in, else a root | `domain.query`, `domain.outcome`, and a page's `domain.query.rows` |
| `Domain.validate R` | internal | the span the read is made in (a story's `read` / `peek`, a `Host` caller's), else a root; only a view or a stream with a validator has one | `domain.read`, `domain.mode` (`get`, `list`) |
| `Domain.rewrite A.R` / `Domain.compact A.C` | client | the span it runs in | `domain.aggregate`, `domain.id`, a rewrite's `domain.rewrite_id` |
| `Domain.compaction C` | internal | its compact span, around `archive` | `domain.aggregate`, `domain.id`, `domain.events` (how many it archives) |

- A command's rejection is its outcome: `domain.outcome` is the rejection's tag and both spans end as a success. <!-- test: tests/platform/telemetry/flows.rs::a_rejection_is_an_outcome_not_an_error -->
  A defect ends a span as one, a saga's rejection and a refused call as a failure, and whatever is still open when
  a run ends (a saga run waiting for a signal, a call nobody answered) as interrupted: every span ends. <!-- test: tests/platform/telemetry/defects.rs::a_run_that_dies_ends_as_a_defect_and_counts_it --> <!-- test: tests/platform/telemetry/sagas.rs::a_run_still_waiting_when_the_story_ends_ends_interrupted -->
- The **correlation id** names a flow. A story's command's is its own id (`story:2`); what a policy sends or
  schedules in reaction keeps its trigger's, a saga run takes its starter's (or its key, started by a story), and
  what its steps send keep it, as does a scheduled command. Events carry it in their `Envelope`
  (`correlation_id`); history and a compaction's roll-up are flows of their own, named after their command id.
- What happens now continues the trace (a policy's reaction is the decide span's child); what runs later starts
  its own and links to its cause: a scheduled command's decide (with no send: upstream's timer commits it on the
  server), a saga run, a projection batch.
- A handler annotates the span it runs in with `cx.annotate(key, value)` in `decide`, `Effects::annotate` in a
  policy or a saga, `Ask::annotate` in a query, and reads its context with `span()`. Nothing else from a payload is
  recorded, but how a span ends: a saga run's rejection, a refused call's error and a query's rejection end their
  span as a failure with the value printed (`Failure("Debit(InsufficientFunds { balance: 100, requested: 600 })")`),
  as upstream's span keeps the `Exit` it ends with. A value is read only when a tracer records it, so a proof's
  symbolic values never are.
- A handler in another language that opens a span of its own inside the one it runs in (upstream's
  `Effect.withSpan` around a client's `send`) acts through `Effects::in_span(context)`: what it sends,
  schedules, unschedules, calls, rewrites or compacts there is that span's child, and a saga run it starts links
  to it. Its tracer minted the context; the runtime only passes it on (tests/platform/telemetry/dynamic.rs).
- A story runs in a span with `InMemory::continuing(context)`, as upstream's runs inside the test's current span:
  what its steps start (a command's send, a query, a rewrite, a compaction) continues it, and a saga run a step
  starts links to it. Without it each starts a trace of its own (tests/platform/telemetry/queries.rs, dynamic.rs).
- **A block that observes itself.** Upstream's Layers trace two blocks inside their implementations: a saga's run
  (`Saga.toLayer` wraps every handler in `observeRun`) and an external system's operations (`ExternalSystem.toLayer`
  wraps every implementation in `observeOps`). A host that runs such implementations says so in the dynamic layer,
  and the runtime then records neither the span nor the metric, and hands the implementation what it traces with:
  - `SagaSpec::observes_runs()`: no `Domain.saga` span and no `domain.runs` for the saga. Its run's handler reads
    what started it with `Effects::run_cause()`: the flow (`correlation_id`) and the span to link to (`trace`).
    What the run sends inside the span its handler opens goes through `Effects::in_span`.
  - `InMemory::adapt_operation(operation, OperationAdapter::observing(adapter))`: no `Domain.external` span and no
    `domain.external.calls` for its calls. The adapter is given each call's arguments and the span of the task
    making the call, which its own span continues. A stubbed call is still recorded by the runtime: the story
    answers it, and no implementation runs.

  Typed sagas and adapters record as before; nothing is switched off (tests/platform/telemetry/observing.rs).
- A tracer that does not record a span answers `None` from `Tracer::start`: the runtime then has no span there,
  as with no tracer (nothing annotates or ends it, and what it would have parented starts a trace of its own).
- Metrics, by upstream's names and attributes: `domain.commands` (aggregate, command, outcome),
  `domain.command.duration` (aggregate, command; 0 on a story's clock, which stands still while a command is
  decided), `domain.events` (aggregate, event), `domain.runs` (kind, consumer, outcome: `ok` or `failed`, a
  saga's rejection tag; an interrupted saga run counts `ok`, as upstream's `outcomeOf` finds no failure in it, and
  its span ends interrupted <!-- test: tests/platform/telemetry/defects.rs::an_interrupted_run_ends_its_span_interrupted_and_counts_ok -->), `domain.lag` (kind, consumer), `domain.projection.batch_size` (consumer),
  `domain.queries` (query, outcome) and `domain.external.calls` (system, operation, outcome).
- **Every run is recorded.** A story runs once per order of its concurrent work that can matter (see "Stories"),
  and each run records its own traces: a `Recorder` holds them all. <!-- test: tests/platform/telemetry/runs.rs::every_run_of_a_story_is_recorded_in_traces_of_its_own --> A story with one order runs once, as
  upstream's does (tests/platform/telemetry/runs.rs). <!-- test: tests/platform/telemetry/runs.rs::a_story_with_one_order_runs_once -->

