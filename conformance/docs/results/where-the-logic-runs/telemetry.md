Up: [conformance/docs/results/where-the-logic-runs.md](../where-the-logic-runs.md)

### Telemetry

| logic | runs in | where |
| --- | --- | --- |
| every span (name, kind, parent, links, attributes, events, outcome), the correlation id of each flow, every metric and its attributes, but those of the last row | library (Rust) | src/runtime/telemetry.rs and its call sites (src/runtime/decide/, deliver/, effects/, rewrite/); src/telemetry/ |
| forwarding them to JavaScript: the tracer's `start` (answering the context it minted), `attribute`, `event`, `end`; the meter's `add`, `record`; integers as numbers | binding (Rust) | wasm/src/telemetry.rs |
| the span a handler runs in: `cx.span` to `decide` (an aggregate's, a decision's) and a query, `fx.span` to a policy and a saga | library (Rust) (`Cx::span`, `Ask::span`, `Effects::span`), handed over by binding (Rust) | wasm/src/callbacks/aggregates.rs, decisions.rs, queries.rs; wasm/src/task/fx.rs |
| a span a handler opens around a client's call (or a saga run's Layer opens around the run): what it sends there continues it | shim (JS) finds the current span and registers the span object (`fx.within`, `RegisterSpan`); library (Rust) parents to it (`DynEffects::in_span`) | shim/story/fx.ts `hostSpan`; wasm/src/task/turn.rs; src/dynamic/effects.rs |
| the span the story runs in: what its steps start continues it | shim (JS) passes the story fiber's current span (`parentSpan`); library (Rust) continues it (`Story::continuing`) | shim/story/telemetry.ts; wasm/src/telemetry.rs; src/story/mod.rs |
| Effect's spans: one per runtime span, made by the story fiber's tracer (`tracer.span`), parent and links the span objects the runtime names by id (one it started, the story's span, or a handler's registered one), times in nanoseconds, the `Exit` it ends with | shim (JS) | shim/story/telemetry.ts `makeTelemetry` |
| the runtime's span as the current span of the handler's Effect (`Effect.withParentSpan`), so `annotateCurrentSpan` lands on it | shim (JS) | shim/story/telemetry.ts `inSpan`; blocks/deciders.ts, consumers.ts (`react`), queries.ts |
| metrics: upstream's metric of the runtime's name (from `Domain.Telemetry`'s exports, by id), `Metric.update(Metric.withAttributes(..), value)` in the story fiber's context | shim (JS) | shim/story/telemetry.ts |
| a saga run's `Domain.saga` span and `domain.runs`, and a real external call's `Domain.external` span and `domain.external.calls`: upstream's own instrumentation inside the saga's Layer (`observeRun`) and the system's (`observeOps`), which the shim runs | upstream (JS), told what to trace with by library (Rust): the saga declared `observesRuns` (`SagaSpec::observes_runs`), its run given its cause (`DynEffects::run_cause`, put in the payload as `__cause`); the adapter `observesCalls` (`OperationAdapter::observing`), its call run in the calling task's span | shim/story/blocks/sagas.ts; host/externals.ts; src/runtime/effects/sagas.rs, calls.rs |

Differences:

- Span times are the story's clock (upstream's: Effect's clock, the TestClock under `it.effect`), so `domain.command.duration` is 0, as the library says.
- A story whose fiber does not trace (`Effect.withTracerEnabled(false)`) is given no tracer; with the default tracer it records Effect's native spans, as upstream's engine would.

