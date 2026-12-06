Up: [wasm/docs/the-api.md](../the-api.md)

### Telemetry

A story given `tracer` or `meter` records the spans and metrics of the library's telemetry (the root
README, "Telemetry") through them; without them it records nothing. The JavaScript tracer owns span
identity: `start` answers the context it minted, and every later call names the span by it.

| Function | Called | Arguments |
| --- | --- | --- |
| `tracer.start(span)` | as the runtime starts a span | `span = { name, kind, parent, links, attributes, at }`: `name` as upstream names it (`Domain.decide Wallet.Debit`), `kind` `"internal" \| "server" \| "client" \| "producer" \| "consumer"`, `parent` a context or `undefined` (a root), `links` `[{ context, attributes }]`, `attributes` by key, `at` the story's clock in epoch ms. Answers the span's context, `{ traceId, spanId, sampled }` |
| `tracer.attribute(context, key, value)` | as the runtime (or a handler, through the library's `annotate`) sets one | the span's context, the key, the value |
| `tracer.event(context, name, at, attributes)` | for each event a decide commits | the event's tag, its commit time, `{ "domain.seq": n }` |
| `tracer.end(context, at, exit)` | once per span | `exit`: `{_tag: "Success"}`, `{_tag: "Failure", error}`, `{_tag: "Defect", defect}` (each a string) or `{_tag: "Interrupted"}` (still open when the run ended) |
| `meter.add(name, value, attributes)` | for each counter update | upstream's metric name (`domain.commands`), the amount, its attributes (`{ "domain.aggregate": "Wallet", ... }`, string values) |
| `meter.record(name, value, attributes)` | for each histogram observation | likewise (`domain.lag`, milliseconds) |

An attribute's value is a string, a number (integers too, never a `BigInt`), a boolean, or an array of
strings (`domain.correlation_ids`). Every order of concurrent work a story explores is recorded, each its
own traces. A handler is given the span it runs in, for its own annotations to land on: `decide`'s and a
decision's `cx.span`, a query's `cx.span`, and `fx.span` in a policy or a saga. If a telemetry
function throws (or `start` answers something that is not a context), nothing more is forwarded, the spans
started meanwhile are not recorded (handlers are given none), and the run rejects with that error
(`code: "CALLBACK"`, `the tracer's start threw: ...`) when the runtime next yields.

- `options.parentSpan` (a context the tracer knows): the span the story runs in (the library's
  `Story::continuing`). What its steps start continues it: a `When`'s send, a query, a rewrite, a
  compaction; a saga run a `Start` step starts links to it. Without it each starts a trace of its own.
- **Blocks that observe themselves** (the library's `SagaSpec::observes_runs` and
  `OperationAdapter::observing`). A saga given `observesRuns: true` traces and counts each run
  itself, as upstream's `Saga.toLayer` does: the runtime records no `Domain.saga` span and no `domain.runs`
  for it, and its `run` reads what started the run from `cause`. What the run sends inside its own span goes
  through `fx.within`, and `fx.span` is `undefined`. An adapter given as `{ call, observesCalls: true }`
  traces and counts each call itself, as upstream's `ExternalSystem.toLayer` does: the runtime records no
  `Domain.external` span and no `domain.external.calls` for its calls, and `call` is given the span of the
  task making the call, for its own span to continue. A stubbed call is still recorded by the runtime.

