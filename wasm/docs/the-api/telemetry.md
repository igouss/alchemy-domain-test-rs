Up: [The API](../the-api.md)

### Telemetry

A story or a host given `tracer` or `meter` records the library's spans and metrics (the root README's
[Telemetry](../../../docs/telemetry.md)) through them; without them it records nothing. The JavaScript tracer owns
span identity: `start` answers the context it minted, and every later call names the span by it.

| Function | Called | Arguments |
| --- | --- | --- |
| `tracer.start(span)` | as a span starts | `{ name, kind, parent, links, attributes, at }`, named as upstream names it; answers `{ traceId, spanId, sampled }` |
| `tracer.attribute(context, key, value)` | as the runtime or a handler sets one | |
| `tracer.event(context, name, at, attributes)` | for each event a decide commits | |
| `tracer.end(context, at, exit)` | once per span | `exit`: `Success`, `Failure`, `Defect`, or `Interrupted` when still open as the run ended |
| `meter.add(name, value, attributes)`, `meter.record(..)` | for each counter update, each histogram observation | upstream's metric name |

A handler is given the span it runs in, for its own annotations to land on: `cx.span` in `decide` and a query,
`fx.span` in a policy or saga. A telemetry function that throws stops all forwarding, and the run rejects with its
error (`CALLBACK`).

`options.parentSpan` is the span the story runs in, as upstream's runs in the test's current span: what its steps
start continues it. A handler that opens a span of its own makes its requests through `fx.within(span)`.

Upstream traces two blocks inside their own implementations: a saga's run (`Saga.toLayer`'s `observeRun`) and an
external system's operations (`ExternalSystem.toLayer`'s `observeOps`). A shim that runs those implementations
says so, so nothing is recorded twice: a saga given `observesRuns: true` gets no `Domain.saga` span and no
`domain.runs` from the runtime, and its `run` reads what started it from `cause`; <!-- test: src/dynamic/binding/tests/telemetry/observing.rs::a_saga_that_observes_its_runs_is_told_its_cause_and_the_runtime_records_no_run --> an adapter given as
`{ call, observesCalls: true }` gets no `Domain.external` span and no `domain.external.calls`, and `call(args, span)`
is given the span of the task making the call. <!-- test: src/dynamic/binding/tests/telemetry/observing.rs::an_adapter_that_observes_its_calls_runs_in_the_callers_span --> A stubbed call is still recorded by the runtime. <!-- test: src/dynamic/binding/tests/telemetry/observing.rs::a_stubbed_operation_is_recorded_by_the_runtime -->
