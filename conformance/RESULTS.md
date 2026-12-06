# Conformance results: upstream Story tests on the wasm Rust runtime

These numbers come from runs made on 2026-12-06 (the last after all of this session's work: see "What changed since the previous results"), with this tree's `wasm/pkg` built from the current sources (`../wasm/build.sh`, what `npm run build:wasm` runs), then `IMPL=wasm node scripts/report.mjs --maxWorkers=2`:

```sh
cd conformance
npm run report:wasm -- --maxWorkers=2     # results/wasm-story.{json,md,trace.jsonl}
IMPL=upstream npm run report              # baseline: results/upstream-story.{json,md}
```

- Upstream: `@alchemy.run/domain` 2.0.0-beta.88 from npm. The tests are read from the checkout at `ALCHEMY_REPO` (HEAD, not the tag).
- Only SUITE=story was run. **The verify suite was not run under IMPL=wasm.**
- Baseline (IMPL=upstream, from an earlier run on the same day; not re-run for this update): 250 passed, 2 failed, 1 skipped. The two failures are:
  - DecisionApi "plain HTTP takes its input as the body": `Bun is not defined` under Node.
  - Query "pages by cursor, and clamps take to the declared maximum": version skew between the HEAD test and the beta.88 package; see README. It passes on wasm.
- **250 passed** (153 ran on wasm, 97 never reached it), 1 failed, 2 skipped. The binding's new host (`createHost`) changes none of this: the rig does not route the 97 to it (see "Tests that never reached the runner"). No model or story in these suites has anything the shim refuses (no trace entry has `removed` or `stepFeatures`).
- The one failure is unrelated to the port (Bun).
- The seam suite: `IMPL=upstream` 5 passed, 1 skipped; `IMPL=wasm` 4 passed, 2 skipped.

## Where the logic runs, per block kind

When upstream's tests run on wasm, three things run code:

- **The library (Rust):** `alchemy_domain_test`, through its public `dynamic` layer (the runtime, the story runner, the report).
- **The binding:** `wasm/src` (Rust), which builds a `ModelSpec` from the JavaScript definition and calls its functions. Its JavaScript glue is `wasm/js/runtime.js`, which holds upstream's partial match and `brief`.
- **The shim:** `conformance/shim/Story.ts` and the modules under `conformance/shim/story/`, which translate upstream's model and steps, and run upstream's own code (the model's functions, its Schemas, the handlers built from the story's Layer, and a few of its internal helpers).

"Runs in" names where the judgement is made. A JavaScript function the library calls is the shim's, even when the library decides when to call it.

### Aggregate

| logic | runs in | where |
| --- | --- | --- |
| the instance a command is for (`keyOf`) | shim (JS, upstream code), called by the binding as the command is built | shim/story/blocks/deciders.ts `aggregateDefs` (`keyOf`); wasm/src/def/commands.rs |
| `decide`, an effectful one included (`decidedAt`, `runInstantly`, `settle`) | shim (JS, upstream code) | shim/story/blocks/deciders.ts `aggregateDefs` (`decide`) |
| the events and rejections a command declares (`UndeclaredDecision`, upstream's `judge`), judged before the aggregate's own `events` | library (Rust) (`CommandSpec::events`, `rejects`); the shim passes each command's tags (a rejection's by upstream's `rejectionTag`) | src/dynamic/declared.rs; src/runtime/decide/aggregate.rs; wasm/src/def/aggregates.rs; shim/story/blocks/deciders.ts `declaration` |
| commit: sequence numbers, envelope, version, the instance index | library (Rust) | src/runtime/inner.rs `commit`, `record` |
| the events the aggregate declares (`UndeclaredEvent`), on every commit (a command's, a decision's for every instance before any commits, given history), a rewrite's replacement and a roll-up | library (Rust) (`AggregateSpec::events`) | src/dynamic/aggregate.rs `declares`; src/runtime/inner.rs `commit`, decide/, rewrite/mod.rs, rewrite/compact.rs; wasm/src/spec/aggregates.rs |
| `evolve` | shim (JS, upstream code), called by the library for each event | shim/story/blocks/deciders.ts `aggregateDefs` (`evolve`) |
| `invariants` | shim (JS, upstream code) for each rule; in a story the library calls them only after a rewrite refolds, and refuses the rewrite (`InvariantBroken`), as upstream's Story does (`Verify` also holds every commit to them) | src/runtime/rewrite/mod.rs; src/runtime/inner.rs `hold_rules` (`Rules::Held`) |
| `reply` | shim (JS, upstream code), with the events of the last `decide` (the shim keeps them) | shim/story/blocks/deciders.ts `lastDecided` |
| `Then` (events, `anyOrder`/`inOrder` groups, nothing new), `Given` | library (Rust) | src/story/run/commands.rs, expected.rs |
| `State` with a plain-JSON partial state | library (Rust) step, binding (JS glue) partial match | wasm/src/steps/mod.rs `partial`; wasm/js/runtime.js `partialMatch` |
| `State` with anything else (a DateTime, a class, a function) | shim (JS, upstream code): upstream's partial or the function, on the decoded state | shim/story/steps.ts `stateCheck` |

Differences: an event or rejection a command does not declare (`DefinitionError: A.decide.C returned 'X', which C does not declare in events`, `... in rejects`) and a decision's event recorded on no instance it read (`UnreadRecord`) are rendered as an undeclared event is, below. An undeclared event has upstream's text, `DefinitionError: A does not declare event 'X'`, and dies with what recorded it: a policy or saga dies with it, as upstream's does. Recorded by a story's own step, it is reported otherwise, and no upstream test can tell (none records an undeclared event; none asserts the text). Upstream's Kernel `Effect.die`s with it (`commit`, which `seed` for a `Given` goes through too; a rewrite's replacement; a decision's commit), and Story.ts reads a step's outcome with `Effect.result`, which takes failures only: the defect escapes `run` past `Effect.catchTag("StepFailed", report)`, and the story's Effect dies with the `DefinitionError` itself, with no `StoryFailure`, no failed step and no step list. The library's runner has no defect for it to escape with (a halt is a host callback's fault): the step that recorded it fails with it, a `StoryFailure` (from the binding, `{ok: false, failure}`) whose reason is `When: DefinitionError: A does not declare event 'X'` (`Given:`, `Rewrite:`, `Compact:`), at that step, with the step list. For a `Given` of a tag no aggregate of the model declares, upstream dies before that, encoding it (`DefinitionError: Unknown event 'X'`); the port has no list of the model's events, and its `Given` (a `DynScenario`'s, and so the binding's, whose shim encodes a `Given`'s events with each event class's own codec) fails with `Given: DefinitionError: A does not declare event 'X'` there too (tests/dynamic/declarations.rs `history_the_aggregate_does_not_declare_fails_the_given`, whose `Loud` no aggregate declares).

### Command

| logic | runs in | where |
| --- | --- | --- |
| what decides a command (an aggregate or a decision), and `nothing in the model decides C` | library (Rust) and binding (Rust) | src/dynamic/model/hosting.rs; src/model/mod.rs; wasm/src/def/commands.rs |
| encoding and decoding by the command's schema | shim (JS, upstream code) | shim/story/session.ts `encodeCommand`; blocks/deciders.ts `decodeCommand` |
| sealing what a command carries as it arrives | library (Rust): the runtime seals every command through its value (`Message::seal`); a JavaScript value's is the binding's JSON walk | src/runtime/decide/mod.rs `resolve`, effects/commands.rs; wasm/src/value.rs `JsVal`, wasm/src/sealed.rs |
| command ids, `Rejected`, `Replied`, an unasserted rejection | library (Rust) | src/runtime/decide/mod.rs; src/story/run/commands.rs, run/mod.rs |

### Decision

| logic | runs in | where |
| --- | --- | --- |
| the instances it reads (`keyOf`) | shim (JS, upstream code) | shim/story/blocks/deciders.ts `decisionDefs` (`keyOf`) |
| reading them, one instance per stream however many slots name it | library (Rust) | src/runtime/decide/decision.rs |
| `decide` (effectful too) | shim (JS, upstream code) | shim/story/blocks/deciders.ts `decisionDefs` (`decide`) |
| what it answered, in order: each event against the command's `events`, a rejection against its `rejects` (`UndeclaredDecision`), and an event not recorded on an instance it read (`UnreadRecord`), each with upstream's text | library (Rust) (`DecisionSpec::events`, `rejects`, `ReadsVal::stray`); the binding hands over an item whose `stream` is none it read as a stray, named by its event's `_tag` | src/runtime/decide/decision.rs `judged`; wasm/src/callbacks/decisions.rs |
| commit order (by stream name), all or none, the receipt's commits | library (Rust) | src/runtime/decide/decision.rs |
| `reply` | shim (JS, upstream code) | shim/story/blocks/deciders.ts `decisionDefs` (`reply`) |

### View

| logic | runs in | where |
| --- | --- | --- |
| which events it consumes (a handler by tag or source, or `events`) | binding (Rust) reads the tags; library (Rust) holds them (`ViewSourceSpec::on`) | wasm/src/def/views.rs `ViewDef::on`; src/runtime/deliver/views.rs |
| route-keyed handlers need the same routes in `keyOf` (`UnmatchedRoute`) | binding (Rust) | wasm/src/def/views.rs |
| which `keyOf` function an event goes to (by tag, then source), its routes, the source's id without one | binding (Rust) | wasm/src/callbacks/keys.rs `routed_keys` |
| the `keyOf`, `evolve` and `emit` functions | shim (JS, upstream code) | shim/story/blocks/consumers.ts `viewDefs` |
| folding as events commit, views over views, cycles refused at build | library (Rust) | src/runtime/deliver/views.rs; src/dynamic/model/hosting.rs, checks.rs |
| the events a view declares (`DefinitionError: V emitted ...`) | library (Rust) (`ViewSpec::events`) | src/runtime/deliver/views.rs |
| `View` with a plain-JSON partial, `Emitted` (plain JSON only) | library (Rust) step, binding (JS glue) partial match | wasm/src/steps/reads.rs |
| `View` with anything else | shim (JS, upstream code) | shim/story/steps.ts `stateCheck` |

### Policy

| logic | runs in | where |
| --- | --- | --- |
| which events it reacts to (`on` tags; `reactsTo`), and each `on` tag one of its sources emits (`NoEmitter`) | library (Rust) (`PolicySourceSpec::on`); `reactsTo` is JS | src/runtime/deliver/policies.rs; src/dynamic/model/checks.rs `no_emitters`; wasm/src/callbacks/policies.rs `reacting` |
| which `keyOf` function a trigger goes to, its routes, the source's id without one | binding (Rust) (routed from the shim in this run) | wasm/src/callbacks/policies.rs `policy_keys` |
| the `keyOf` functions | shim (JS, upstream code) | shim/story/blocks/consumers.ts `keyedBy` |
| one trigger per key at a time, turns, every order that can matter | library (Rust) | src/runtime/drive.rs, access.rs |
| the handler, built per run from the story's Layer | shim (JS, upstream code); each effect it asks for is performed by binding (Rust) through `DynEffects` | shim/story/layer.ts `buildRun`, blocks/consumers.ts `policyDefs` (`react`); wasm/src/task/ |

### Projection

| logic | runs in | where |
| --- | --- | --- |
| `on`, which `keyOf` function an input goes to, routes, positions | binding (Rust) and library (Rust) | wasm/src/callbacks/projections.rs; src/runtime/deliver/projections.rs |
| the `keyOf` functions, the handler and its `rewrite` handler (`runInstantly`) | shim (JS, upstream code) | shim/story/blocks/consumers.ts `projectionDefs` |
| whether a run's implementation has a `rewrite` handler | shim (JS) reads it from the run's Layer (`followsRewrites(run)`); library (Rust) per run (`ProjectionHandler::follows`) | shim/story/blocks/consumers.ts `projectionDefs`; wasm/src/callbacks/projections.rs `rewrite_of` |
| which projections a rewrite reaches (`rewriteReach`: the tags it changes, through views, by each consumer's `on`), and refusing the model when a run builds handlers that do not follow one it reaches (`MissingRewriteHandler`) | library (Rust) | src/dynamic/model/reach.rs; src/runtime/handlers.rs `unfollowed` |
| the tags a rewrite changes (`Object.keys(events)`), a view's tags per source (its `evolve`/`emit` keys and `events`) | shim (JS) passes `changes`; binding (Rust) reads a view's handlers | shim/story/blocks/revisions.ts; wasm/src/def/views.rs `ViewDef::on` |
| an append to a stream it does not list in `writes` | library (Rust) | src/runtime/deliver/projections.rs |
| an append with an origin other than the input being handled (`ForeignAppend`) | shim (JS, upstream code) (the origin is a JS object's identity) | shim/story/host/clients.ts `hostStreams` (`append`) |
| what a rewrite hands each projection (before, after, position) | library (Rust) | src/runtime/rewrite/revise.rs; src/runtime/deliver/projections.rs |

### Stream

| logic | runs in | where |
| --- | --- | --- |
| the keyed append-only log, entries' seq, `Streamed` | library (Rust) | src/runtime/deliver/projections.rs; src/story/run/reads.rs |
| two writers, a stream not in the model (at build) | library (Rust) | src/dynamic/model/hosting.rs |
| reading a stream outside a step (`peek`, `watch`, `events`, `list`) | not ported: the shim dies `not ported` | shim/story/host/clients.ts `hostStreams` |

### Query

| logic | runs in | where |
| --- | --- | --- |
| `paged` (the declaration) | binding (Rust): a paged query is a `QuerySpec::paged` | wasm/src/def/queries.rs, spec/queries.rs |
| `take` (an option of the implementation each run builds) | shim (JS) reads it from the run's Layer (`take(run)`); the binding reads it once per run | shim/story/blocks/queries.ts `queryDefs` (`take`); wasm/src/callbacks/queries.rs `take` |
| `take` clamped between 1 and `max` (`default` when not given), to the run's `take` | library (Rust) (`Take::clamp`); the binding floors a JS number (`NaN`: the default; an infinity: either bound) | src/query.rs, src/story/run/reads.rs; wasm/src/shapes.rs `page`, callbacks/queries.rs `take` |
| the handler, under the services provided (`runInstantly`) | shim (JS, upstream code) | shim/story/blocks/queries.ts `queryDefs` (`handle`) |
| what it reads (views, aggregates, the vault's `open`) | library (Rust), handed over by binding (Rust) | wasm/src/callbacks/queries.rs `ask_context` |
| `Query` with plain-JSON `rows` or `partial`; a rejection asserted next | library (Rust) step, binding (JS glue) partial match | wasm/src/steps/reads.rs |
| `Query` with a function | shim (JS, upstream code), on the answer decoded by the wire schema | shim/story/steps.ts |

### Saga

| logic | runs in | where |
| --- | --- | --- |
| the workflow and its activities | shim (JS, upstream code) (upstream's workflow on the shim's `WorkflowEngine`) | shim/story/blocks/sagas.ts `sagaDefs`, session.ts `runEffect`; host/sagas.ts `workflowEngine` |
| each effect it asks for (send, call, sleep, wait, start) | binding (Rust) through `DynEffects` | wasm/src/task/ |
| starting once per key, `status`, `result`, the `Saga` step | library (Rust) | src/runtime/effects/sagas.rs; src/story/run/sagas.rs |
| sleeps (`DurableClock`) and waits with a timeout, on the story's clock | library (Rust) | src/runtime/effects/sagas.rs |
| `run.interrupt`: marking the run, waking it where it waits, each wait answering `Interrupted`, `Interrupted` status (a death, then a rejection, outranks it), a waiter of its result interrupted with it | library (Rust) | src/runtime/inner.rs `interrupt`, `end_run`; src/runtime/effects/sagas.rs, calls.rs; src/runtime/drive.rs |
| stopping the workflow where it waits, its compensations, ending interrupted | shim (JS, upstream code): a wait that rejects `INTERRUPTED` marks the run's workflow instance and interrupts the fiber, as upstream's engine does; an interrupt-only exit ends with `fx.interrupted()` | shim/story/fx.ts `fxAwait`; shim/story/blocks/sagas.ts, consumers.ts; host/sagas.ts `interrupt` |

A run that dies keeps the value it died with (T3): the library's `Defect` carries it (`Defect::with_value`/`with_val`) beside its text, and the binding's is the value JavaScript threw or rejected with (wasm/src/value.rs `Thrown`). `fx.status` and the host's `deaths()` answer `{_tag: "Died", defect}` with that value, a task awaiting `fx.result` dies with the run's own defect (upstream's `Run.result`), and a `Saga` step with a `defect` compares `String(defect)`, as upstream's `statusJson` does.

### Signal

| logic | runs in | where |
| --- | --- | --- |
| the `Signal` step, delivering to a run that waits or will wait, a signal racing the wait | library (Rust) | src/runtime/effects/sagas.rs; src/story/run/sagas.rs |
| encoding the value | shim (JS, upstream code) | shim/story/steps.ts (`Signal`), host/sagas.ts (`signal`) |

### Operation (external systems)

| logic | runs in | where |
| --- | --- | --- |
| declared operations; a call to another dies | library (Rust) (`ModelSpec::operation`) | src/runtime/effects/calls.rs |
| stubs, pending calls in order, `call_as` tags, `Answer`, `Returned` | library (Rust) | src/story/run/calls.rs |
| `Call` with plain-JSON arguments | library (Rust) step, binding (JS glue) partial match (routed from the shim in this run) | wasm/src/steps/calls.rs |
| `Call` with anything else | shim (JS, upstream code): upstream's partial | shim/story/steps.ts |
| adapters | JS (the story's options), awaited by binding (Rust) as a real call | wasm/src/task/calls.rs `adapt` |
| arguments the operation's schema rejects (`ExternalSystemSchemaError`) | shim (JS, upstream code) | shim/story/host/externals.ts |

### Rewrite

| logic | runs in | where |
| --- | --- | --- |
| whether a rewrite is listed; the run id | library (Rust) | src/runtime/rewrite/mod.rs |
| what to do with each stored event (keep, replace, remove) | shim (JS, upstream code) | shim/story/blocks/revisions.ts `rewriteDefs` (`events`) |
| refold, the invariants, gaps in seq, rebuilding views, handing projections what changed, the receipt | library (Rust) | src/runtime/rewrite/mod.rs, revise.rs |
| a replacement event the aggregate does not declare (`UndeclaredEvent`), before it is folded | library (Rust) (`AggregateSpec::events`) | src/runtime/rewrite/mod.rs |

### Compaction

| logic | runs in | where |
| --- | --- | --- |
| `rollup` | shim (JS, upstream code) | shim/story/blocks/revisions.ts `compactionDefs` (`rollup`) |
| folding it back (`CompactionLossy`), committing it, removing what it replaces | library (Rust) | src/runtime/rewrite/compact.rs |
| `archive` (the handler from the story's Layer) | shim (JS, upstream code) | shim/story/blocks/revisions.ts `compactionDefs` (`archive`) |

### Services and middleware

| logic | runs in | where |
| --- | --- | --- |
| `provide`: the service, by key, for every later send | library (Rust) (`DynScenario::provide`) | wasm/src/steps/environment.rs |
| `provideWith`'s `make`, once per command, with the instances it is for | shim (JS, upstream code), given the command and the instances the library routed (`Sent::targets`; routed from the shim in this run) | shim/story/steps.ts `Provide`; wasm/src/steps/environment.rs `provide` |
| the services `decide` and a query read, as an Effect context | shim (JS, upstream code) | shim/story/session.ts `servicesOf` |
| services a policy provides around a send (`RequestContext.capture`/`restore`) | shim (JS, upstream code) captures; binding (Rust) applies with `Effects::with` | shim/story/session.ts `carried`; wasm/src/task/commands.rs `providing` |
| Api middleware | not ported (a model with Apis is refused) |  |

### Sealing and the vault

| logic | runs in | where |
| --- | --- | --- |
| sealing every plain sealed value a command carries as it arrives (and as it is scheduled): upstream's `settle` (Model.ts, over `Vault.settle`) | library (Rust), through the value's `Message::seal`; for a JavaScript value the binding (Rust) walks its JSON for `{subject, box}` (upstream's `findPlain`) and seals each with the library's `Seal` | src/runtime/decide/mod.rs `resolve`, client/schedules.rs; wasm/src/value.rs, sealed.rs |
| an event that holds a plain value is never stored (`Unsealed`, upstream's text): a commit (a command's, a decision's, a `Given`), a rewrite's replacement, a roll-up, a view's emitted event, a projection's append or replacement | library (Rust), through the value's `Message::unsealed` (the same JSON walk for a JavaScript value) | src/vault.rs `Unsealed`; src/dynamic/aggregate.rs `stores`; src/runtime/inner.rs, decide/, rewrite/, deliver/ |
| the test vault: opening, shredding, a subject sealed again staying shredded | library (Rust) | src/vault.rs |
| the `Vault` service user code calls (`seal`, `open`) and the schema of the value | shim (JS, upstream code), through `fx.seal`/`fx.open` to the library | shim/story/host/vault.ts |
| `Vault.settle` (upstream's internal: one value still plain sealed, one sealed kept) | library (Rust), `Effects::settle`, the same `Message::seal` the runtime seals a command with; the shim's `settle` calls it through `fx.settle` | src/runtime/effects/mod.rs; wasm/src/task/fx.rs; shim/story/host/vault.ts |

Differences: `Unsealed` is rendered as an undeclared event is (see the Aggregate table's Differences): a story's own step fails with it (`When: Unsealed: ...`, `Given:`, `Rewrite:`, `Compact:`), a `StoryFailure` at that step, where upstream's Kernel `Effect.die`s with it as it encodes the event, the defect escapes the step's `Effect.result`, and the story's Effect dies with it, with no `StoryFailure`; a policy, saga or projection dies with it, as upstream's does. `VaultMissing` cannot arise: a story always has its vault. No upstream Story test asserts `Unsealed`: Vault.test.ts's one (`import` of an event holding a plain value) runs upstream's own model client, never the port (it is not in the wasm trace; `import` is not ported).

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
| a saga run's `Domain.saga` span and `domain.runs`, and a real external call's `Domain.external` span and `domain.external.calls`: upstream's own instrumentation inside the saga's Layer (`observeRun`) and the system's (`observeOps`), which the shim runs | upstream (JS), told what to trace with by library (Rust): the saga declared `observesRuns` (`SagaSpec::observes_runs`), its run given its cause (`DynEffects::run_cause`, put in the payload as `__cause`); the adapter `observesCalls` (`DynStory::adapt_operation_observing`), its call run in the calling task's span | shim/story/blocks/sagas.ts; host/externals.ts; src/runtime/effects/sagas.rs, calls.rs |

Differences:

- Span times are the story's clock (upstream's: Effect's clock, the TestClock under `it.effect`), so `domain.command.duration` is 0, as the library says.
- A story whose fiber does not trace (`Effect.withTracerEnabled(false)`) is given no tracer; with the default tracer it records Effect's native spans, as upstream's engine would.

### Time and the clock

| logic | runs in | where |
| --- | --- | --- |
| the story's clock; `Clock` and `Advance`; a time that is not one, a step back | library (Rust) (`ClockAt`, `Advance`), parsed by binding (Rust) | src/story/dyn_scenario/environment.rs; wasm/src/steps/environment.rs |
| a `DateTime` or a `Duration` to milliseconds | shim (JS, upstream code) | shim/story/steps.ts `Clock`, `Advance` |
| what is due (schedules, sleeps, wait timeouts) | library (Rust) | src/runtime/effects/commands.rs, effects/sagas.rs, drive.rs |
| the `Clock` Effect code reads (`decide`'s `now`, a saga's clock) | shim (JS, upstream code), set from the `now` the binding passes | shim/story/session.ts `time`, blocks/sagas.ts `sagaClock` |

### Report rendering

| logic | runs in | where |
| --- | --- | --- |
| the failure: step, reason, the step list, events so far, the order it failed in | library (Rust) | src/story/report.rs |
| how values and terms are written (upstream's `show`, `brief`, `anyOrder(..)`) | binding (Rust) `Dialect`, with `show`/`brief` computed in binding (JS glue) | wasm/src/dialect.rs; wasm/js/runtime.js |
| upstream's `StoryFailure` | shim (JS, upstream code): built from the report's fields as they are; no text is rewritten | shim/Story.ts (`make`) |

## Routing decisions (stage 3c)

Where the library implements a judgement the shim made in JavaScript, the shim now hands it to the binding, unless an upstream test needs upstream's own text or behaviour:

- **Routed: a policy's `keyOf`.** The shim computed upstream's `keyRoute` itself (by tag, then source, then routes). It now passes the functions as it does for views and projections (`keyedBy`), and the binding picks them (`routed_keys`, wasm/src/callbacks/keys.rs). Same results: no test changed.
- **Routed: `Call` with plain-JSON arguments.** They go to the binding's `args` partial match, as a plain-JSON state already did. Anything else stays upstream's partial in the shim, because the binding cannot decode it.
- **Routed: the instances `provideWith` sees for a decision's command.** The shim recomputed them with upstream's `keyOf`; it now maps the ones the runtime routed (`Sent::targets`). An id reaches `make` as the runtime's string, where upstream would pass the `keyOf`'s own value. No upstream test gives a decision's command to `provideWith`.
- **Added, not routed: an aggregate's `events`.** The shim made no such check (upstream's kernel does, as `UndeclaredEvent`). It now passes the tags, and the library's own check runs, with upstream's text and reach (see the Aggregate table for how a story's step reports it).
- **Routed (T3): `judge`.** The shim judged each decision against its command's `events` and `rejects` with upstream's own `judge`, and the binding refused a decision's event recorded on an instance it did not read as a fault of the run. Both are the library's now (`CommandSpec::events`/`rejects`, `DecisionSpec::events`/`rejects`, `ReadsVal::stray`), judged in upstream's order (a decision's items one by one, unread before undeclared), with upstream's texts, as a defect of what sent the command; the shim passes each command's declared tags. No test changed outcome: none answers an undeclared event or rejection.
- **Routed (T3): the model's build checks.** The binding refused nothing about a rewrite's reach, a shared name or a query's waits, and the shim checked a projection's, view's and policy's `on` itself. The library refuses them now, with upstream's texts (`MissingRewriteHandler`, "Two entities are named 'X'", "Q waits for R, which is not in the Domain", "Policy P: none of S emits 'E'"); the shim passes a rewrite's `changes` and a query's `waitsFor`. No test changed outcome.
- **Removed (T3): a died run's defect as text.** `fx.status` answered a dead run's defect as text, and the shim refused a handler that read it (`not ported`). The runtime keeps the value now (`Defect::with_value`), and the shim passes `fx.status`'s answer through. No test changed outcome: none reads a dead run's defect from a handler.
- **Added (T3): command ids.** The shim refused `DecideContext.commandId` and an aggregate's `DecideContext.version`, a `when` with a `commandId`, a client's `send` with a `commandId` (`not ported`), and a receipt's `events` (which `fx.send` already answered). The library gives `decide` the id and the version now (`Cx::command_id`, `Cx::version`; any in a proof), sends a story's command under the id given and every policy's or saga's under one it names with the Host's idempotency (`Scenario::when_as`, `Effects::send_as`, `DynEffects::send_val_as`): sent again it answers its first receipt, another command under it is upstream's `CommandIdReused`, a rejection a story asserts (`Dialect::reused`: the binding's is upstream's `{_tag, commandId}`). The shim passes `cx.commandId`, `cx.version`, the step's and the send's `commandId`, and decodes the receipt's events with their classes. No test changed outcome: none names a command id or reads one.
- **Added (T3): stream writes in either projection handler.** The shim refused `Stream.append` in a projection's `rewrite` handler and `Stream.rewrite` in its write handler (`not ported`). Upstream refuses neither (Model.ts `streamHost`): a rewrite replaces the entries appended for the input's `(source, sourceSeq)` (Platform.ts `reviseEntries`), and an append is admitted after the key's last entry (InMemory.ts `admitStreamWrite`: a rewritten input is a new row of the key's input log, `reviseIntake`, so its origin is after the key's; a story holds no older generation or inherited root that would drop it). The library takes both from either handler, in the order written (`projection::StreamWrites`, which replaces `Appends` and `Replaces`); the binding's handlers answer `{stream, event}` or `{stream, events}` from either; the shim's sink passes both through. A probe of upstream's runner (an append then a rewrite in the write handler over two inputs; a rewrite then an append in the rewrite handler) gave the entries and seqs the native tests expect. No test changed outcome: none writes so.
- **Changed (T3): what a rewrite hands a projection.** The runtime handed a projection's `rewrite` handler each changed input at its original position, one input per route each a batch of its own, and an event a rewrite newly gave a key as a `rewrite` input with no `before`. Upstream's in-memory platform (InMemory.ts `reviseIntake`, Kernel.ts `projectionRewrites`), and a probe of its runner, take a changed or removed input as a new row of the key's input log, one batch with an input per route the key had or has, sharing the row's position, and an event newly given to a key as an ordinary input for `project`. The runtime does so now (src/runtime/rewrite/revise.rs); a `Rewritten`'s `state` is the source's state now unless the event is gone. No test changed outcome: none reads a rewritten input's position or moves an event to another key of a projection.
- **Decided (T3): projection batching and versions stay not ported.** Reasons in README.md "What is not ported" (Of projections). Upstream's story, probed with a `batch: { size: 100 }` Layer (scratchpad probe, sizes `[3, 1, 1, 1]`), hands a `given`'s events as one batch and each event a `when` commits as a batch of one; the shim hands every input one at a time, so it differs only in the `given`. The cloudflare example's `Ledger` (`batch: { size: 100 }`, one store round-trip per batch) runs so in the 19 Bank.story.test.ts stories that reach it, which pass; none reads the batches' telemetry. Refusing such a Layer instead took those 19 passes away (tried: 231 passed), so the shim keeps running it. No test changed outcome.
- **Added (T3): a host may leave out view folds.** Upstream's `telemetry: { views: false }` as a model is hosted (Telemetry.ts, Kernel.ts `observe`) is `HostBuilder::trace_views(false)` and `createHost`'s `telemetry.views`. Stories trace every fold, as upstream's do. No test changed outcome: no story test hosts a model.
- **Added (T3): `Vault.settle`.** The shim refused the `Vault` service's `settle` (`not ported`). Upstream's `settle` (Model.ts) seals a command's plain values through it before the command is stored, which is what the runtime does to a command as it arrives (`Message::seal`); the library exposes that for any value now (`Effects::settle`), the binding as `fx.settle`, and the shim's `settle` calls it. No test changed outcome: none calls it (it is internal upstream).
- **Added (T3): a saga run's `interrupt`.** The shim refused `run.interrupt` and a `Saga` step expecting `Interrupted` (`not ported`). The library interrupts a run now (`Run::interrupt`, `DynEffects::interrupt_saga`, `Host::interrupt`): its waits answer `Interrupted`, and the shim turns that into upstream's own interruption of the workflow, whose compensations run in upstream's code. No test changed outcome: none interrupts a run.
- **Added (T6): a client's `rewriteId`.** The shim refused an aggregate client's `rewrite` given upstream's `Rewrite.Options` `rewriteId` (`not ported`). The binding's `fx.rewrite` takes the options now and hands them to the library's `RewriteOptions` (`DynEffects::rewrite_on`), as a host's `rewrite` already did: run again under an id the instance has seen, it changes nothing and answers the first receipt. The shim passes the id through. No test changed outcome: no story names a rewrite id (Rewrite.test.ts's "a rewrite runs once per id" runs upstream's own InMemory client; its host mirror is tests/host/rewrites.rs `a_rewrite_runs_once_per_id_and_changes_nothing_the_second_time`). Upstream's `quietly` stays refused: it is `@internal`, used only by Verify.
- **Kept in the shim:**
  - `decidedAt`, `settle`, `runInstantly`: they run the user's Effect.
  - `ForeignAppend`: it needs a JS object's identity.
  - Partial matches on values that are not plain JSON.
  - Encoding and decoding by upstream's schemas.


## How the tests were counted

Every test is counted exactly once, in one column.

**Passes are split by the shim's trace:**

- "ran on wasm": at least one story in the test reached the Rust runtime. In the trace that is `ranWasm: true`: `runStory` returned, or rejected while running (CALLBACK or PANIC).
- "never reached wasm": the test passed without that. These tests do not call the shim's story at all. They use upstream's own clients and hosts in the test body, or they check model construction, Api wiring or key stores. They exercise upstream only, and are listed under "Tests that never reached the runner".

**Checks against false passes:**

- No passing test has a story whose trace says `not-ported`. A swallowed not-ported death would show up here.
- Tests whose stories fail by design (`Effect.flip`) assert text from the Rust report, which the binding writes in upstream's dialect (see "(b) Wording" below). A few of those checks are loose, such as `toContain("TooBig")`.

**Failures:**

- **(a) not ported:** the story died with `not ported: <feature>`.
  - Hand-assigned exceptions, which fail on an assertion and not on the not-ported mechanism:
    - None in this run.
- **(b) wording, (c) behaviour, (d) binding/shim limit, (e) unrelated:** assigned by hand, by reading each failure against the Rust output. The lists are the sections below.

## Per file (a model with any block the port lacks is refused)

| file | total | pass, ran on wasm | pass, never reached wasm | (a) not ported | (b) wording | (c) divergence | (d) binding/shim limit | (e) unrelated | skipped |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Domain/Books.test.ts | 2 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| Domain/DecisionApi.test.ts | 7 | 3 | 3 | 0 | 0 | 0 | 0 | 1 | 0 |
| Domain/Key.test.ts | 6 | 4 | 2 | 0 | 0 | 0 | 0 | 0 | 0 |
| Domain/Projection.test.ts | 10 | 4 | 6 | 0 | 0 | 0 | 0 | 0 | 0 |
| Domain/Query.test.ts | 19 | 7 | 12 | 0 | 0 | 0 | 0 | 0 | 0 |
| Domain/Rewrite.test.ts | 38 | 2 | 36 | 0 | 0 | 0 | 0 | 0 | 0 |
| Domain/Saga.test.ts | 15 | 12 | 3 | 0 | 0 | 0 | 0 | 0 | 0 |
| Domain/Schedule.test.ts | 16 | 6 | 10 | 0 | 0 | 0 | 0 | 0 | 0 |
| Domain/Story.test.ts | 60 | 57 | 3 | 0 | 0 | 0 | 0 | 0 | 0 |
| Domain/StoryOrder.test.ts | 11 | 11 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| Domain/Telemetry.test.ts | 10 | 8 | 2 | 0 | 0 | 0 | 0 | 0 | 0 |
| Domain/Vault.test.ts | 18 | 1 | 17 | 0 | 0 | 0 | 0 | 0 | 0 |
| seam/seam.test.ts | 6 | 1 | 3 | 0 | 0 | 0 | 0 | 0 | 2 |
| cloudflare-domain/Address.test.ts | 2 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| cloudflare-domain/Bank.story.test.ts | 23 | 23 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| cluster-domain/Bank.story.test.ts | 10 | 10 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| **total** | **253** | **153** | **97** | **0** | **0** | **0** | **0** | **1** | **2** |

## What changed since the previous results

This session (telemetry, the host, the pieces left unported, Verify's parity with upstream's search): 250 passes (153 ran on wasm), up from 240 (143). A per-test diff against the run before the session shows one change, the ten telemetry tests (Telemetry.test.ts's eight story tests, Query.test.ts's "a handler scopes a cross-key result to what the caller may see" and "counts queries by outcome"), which pass now; every run since gave the same outcomes, test for test.

- **Telemetry (the +10).** The library's telemetry (T1a: src/telemetry/, src/runtime/telemetry.rs) reaches Effect through the binding's tracer and meter (wasm/src/telemetry.rs) and the shim (shim/story/telemetry.ts); see the Telemetry table above. The library gained `DynEffects::in_span`, for a host's own span around what a handler asks for (tests/telemetry/dynamic.rs). The envelope's `correlationId` now reaches `evolve`, a projection's input, a rewrite's `events` and a compaction's `archive`. Then, with the same outcomes test for test: upstream's own instrumentation of a saga run and a real call (`observeRun`, `observeOps`) runs, the runtime told by `SagaSpec::observes_runs` and `DynStory::adapt_operation_observing` to record neither and to hand over the run's cause and the caller's span (tests/telemetry/observing.rs); a story continues the span its fiber runs in (`Story::continuing`); a handler's own span is the span object the runtime's spans continue; `Tracer::start` answers `None` for a span it does not record; and a policy's trigger, a view's fold and every `keyOf` get the whole envelope, `commandId` and `correlationId` included (tests/envelopes.rs, tests/dynamic/envelopes.rs), so no envelope field is not ported any more.
- **The host** (the library's `Host` and `DynHost`, the binding's `createHost`): no test changed outcome, as the rig does not route the 97 tests that never reach the runner to it (see "Which of them use upstream's InMemory"); 27 of them have a native mirror on the port's host instead.
- **Pieces that were not ported** (see "Routing decisions"): `judge` routed to the library; the model's build checks (`MissingRewriteHandler`, `DuplicateName`, `UnknownWait`, `NoEmitter`); a died run's defect kept as its value, not its text; command ids; stream writes in either projection handler; what a rewrite hands a projection; `Vault.settle`; a saga run's `interrupt`; a host's view folds left untraced; a client's `rewriteId`. No test changed outcome: every story passes through some of them (the build checks, `judge`, a projection's stream writes, a rewrite's revisions), and none exercises what changed (see each entry there).
- **Verify's parity** (the search keeps the shortest story of every broken rule and goes on past the first, `Report::stopped`; relations checked as rules; a command proved to keep its state one its type allows): native tests only (`cargo test --test upstream`, `-p alchemy-domain-prove --test upstream`; see conformance/README.md). The verify suite was not run under IMPL=wasm, so no result here comes from it.

Stage 3c: the same 240 passes (143 ran on wasm), test for test. The binding uses only the library's public `dynamic` API. The library's typed traits lost every hidden method the binding used to reach. The shim routes three judgements to the binding and passes an aggregate's `events` (see "Routing decisions"). None of this changed a test's outcome.

Wave 5: the same 240 passes (143 ran on wasm), test for test. The shim's lenient mode (`CONFORMANCE_LENIENT=1`, which ran a model without the blocks the port lacks) is gone: it dropped nothing in these suites, and a model the port cannot run whole is refused. The story's Layer is now built per explored order, as upstream builds it (the model holds factories, and each run of it builds its handlers afresh; README.md, "How the shim works"): no test's outcome changed with it. Exploration now orders units by what they read and write (the root README, "A story runs every order of concurrent work that can matter"), which tries every order upstream tries and more (a command refused in one order and accepted in another, a read racing a write): no test's outcome changed with that either, so the shim has no mode with upstream's narrower relation.

Wave 4: strict went from 210 passes (113 ran on wasm) to 240 (143 ran on wasm); lenient from 231 to 240. Books, Rewrite's two Story tests, Address and all of cloudflare-domain Bank.story now run on wasm in strict mode. What did it, all in the library first, with native tests, then the binding and the shim:

- **Rewrites and compactions** (src/rewrite.rs, src/runtime/rewrite/, from Rewrite.ts, Compaction.ts, InMemory.ts, Kernel.ts): a `Rewrite` keeps, replaces or removes an instance's stored events, refolds its state, refuses one that breaks an invariant, and rebuilds the views and projections built from it (a projection's `rewrite` handler gets each key's before and after); a `Compaction` appends a roll-up and removes what it replaces, refusing a lossy one. Steps `rewrite` and `compact`, `Effects::rewrite`/`compact`. Native tests: tests/rewrites/ (rewriting.rs, compacting.rs).
- **The vault** (src/vault.rs, from Vault.ts): `Sealed<T>`, `Command::seal` with a runtime-only `Seal` (since replaced: the runtime seals every command through `Message::seal`, and refuses to store a plain value, upstream's `Unsealed`), the story's test vault (`Vault`, upstream's `VaultTest`), `Ask::open`, `Effects::open`/`seal`/`shred`, and the `shred` step. Native tests: tests/vault.rs.
- **D5, services a policy provides around a send** (binding and shim): `fx.send` and `fx.schedule` take the services the caller provided (upstream's `RequestContext.capture`), and the binding applies them with the library's `Effects::with` before sending. The two Bank.story tests D5 blocked pass.

Wave 3, for reference: strict went from 194 to 210 passes; lenient from 213 to 231. It brought projections and streams, keyed policies over several sources, queries and decisions. Wave 2 brought a saga run's handle, scheduled commands by id and the commit envelope; wave 1 views that emit, `keyOf` routes, policies on views, upstream's report wording, patterns, `Advance`, `Redacted`, turns, and `all`/`join`/`race`.

## Porting backlog

| feature | tests it blocks | gap | what is missing |
| --- | ---: | --- | --- |
| Apis | 0 | library + binding | `defineModel` refuses a model's `apis`; no Story test's model has one. |

## (c) Behavioural divergences

None found in this run.

### C1 (resolved). The first order the runtime explored was not upstream's

- **Tests (3), all in StoryOrder.test.ts:** "a story runs each order of two writers to one stream", "an ordered then fails, every time, in the order it does not hold", "an outcome that depends on the order fails in the order that changes it". All three pass now.
- **Before:** a saga's `Settle` triggers the `Settlement` policy, which writes the Registry, while the saga's next activity hashes (Web Crypto), then sends `Admit` to the same Registry. Upstream explores `Recorded → Admitted` first; Rust explored `Admitted → Recorded` first, so a story whose `then` holds only in upstream's first order failed in Rust's first order, with `order: []`.
- **Now:** a policy's reaction to one event is one turn, sends and all (only a saga yields at a send, `src/runtime/effects/`), and reads and view folds were not writes, so they ordered nothing (since wave 5 a unit that reads what another writes is ordered against it, which changed none of these tests). The first order explored is upstream's; the failure these tests expect comes in the second, with `in another order of concurrent work: saga Process/subject → Admit (step 2) ran before policy Settlement ← Settled (Subject/subject#2)`. The driver's `Busy` rule (a task waiting for its host keeps its turn) is unchanged, and its own test in `src/runtime/drive.rs` still passes. The binding now releases its hold once the host is idle when the handler has effects in flight (D1 below); with nothing in flight it holds as before. The three StoryOrder tests pass with it.

## (d) Limits of the binding or the shim

None open.

### D5 (resolved). A policy could not provide services to the commands it sends

- **Tests (2), cloudflare-domain/Bank.story.test.ts:** "a risky withdrawal freezes the account (an external system call suspends until answered)" and "race: the account is closed while the fraud check is pending". Both pass.
- **Before:** upstream's `FraudReview` policy sends `FreezeAccount` inside `Effect.provideService(CurrentActor, system("FraudReview"))`; the binding's `fx.send` took no services, so `decide` died `Service not found: Bank/CurrentActor`.
- **Now:** the shim's aggregate and decision clients capture the request context where `send` or `schedule` runs, as upstream's `RequestContext.capture` does, and pass it with the command; a service the story provides goes as its `Provide` step passes it, any other encoded and restored for `decide` (`RequestContext.restore`). The binding (wasm/src/task/commands.rs `providing`) maps each key to its service slot and applies it with `Effects::with`, over the story's provided services. Smoke check: "provided services reach decide" in wasm/smoke/binding.mjs.

### D1 (resolved). A handler's requests were performed one at a time

- **Tests (4):** Saga.test.ts "waits for a signal before it runs" and "rejects when the wait times out on the story's clock" (`DurableDeferred.raceAll` of a signal against `DurableClock.sleep("24 hours")`); Story.test.ts "a policy waits on several calls at once" and "a saga runs two activities at once" (`Effect.forEach` with `concurrency: "unbounded"`). All four pass now.
- **Before:** the binding performed a handler's requests in order, each once the one before it settled, so the second call was not pending when the story checked it, and a race's losing wait held the task's queue.
- **Now, library:** `all`, `join` and `race` (src/concurrent.rs) poll their branches together, and when several branches of one task pause in one poll their notes merge (`Note::merge`, src/runtime/mod.rs: a death wins, then a yield, then a hold, then the earliest wake-up). A branch waiting on a real call keeps the task polled when that ends. A stubbed call a lost race was waiting on is withdrawn. Native tests: tests/orders/calls.rs `a_policy_waits_on_several_calls_at_once`, `the_first_effect_to_end_wins_a_race`.
- **Now, binding** (wasm/src/task/turn.rs): a handler's requests are performed together, each polled once per poll of the task. After the handler last ran, the task holds its turn until the host is idle (a `setTimeout(0)` tick), then waits on its effects in flight; with nothing in flight it holds as before. The trace counts overlapping requests in each of the four (`overlappingRequests`: 1, 1, 1 and 3 for "waits for a signal before it runs").
- **Limit left:** a handler that asks for effects at once and then awaits its own timers or I/O (not `fx`) may park on the effects in flight before it asks for the next one (wasm/README). No test here does.

### D2, D3, D4 (resolved)

- **D2. Redacted values were printed in clear** (Story.test.ts "a report never prints a redacted value"): the library has `Redacted<T>`, compared by value and printed `<redacted>`. The shim's codecs mark upstream's `Redacted` values `{"~redacted": json}`, and the binding's values print them `<redacted>` while comparing the value. The test passes.
- **D3. A partial state check could not show what it expected** (Story.test.ts "a partial state that does not match fails"): the library's `state` and `view` take a pattern (`Matches<T>`) whose `Debug` form is what a failure shows as expected; the binding's `partial` is one. The test passes.
- **D4. `advance` by a negative or non-finite duration was refused before the story ran** (Story.test.ts "advance by a negative duration fails", "advance by something that is not a duration fails"): the library's `advance` takes an `Advance` (`By`, `Back`, `Invalid`), and the last two fail at their step: `Advance: the clock only moves forward, not by -1h`, `Advance: Infinity is not a duration`. Both tests pass.
## (b) Wording: upstream says X / Rust says Y

None. The library's report takes a `Dialect` (src/story/dialect.rs), and the binding gives it upstream's (wasm/src/dialect.rs): values on the `expected`/`actual` lines as upstream's `show` (`[{"_tag":"Recorded"},...]`), values in the step list as upstream's `brief` (`Incremented { by: 2, total: 2 }`), `anyOrder(..)`/`inOrder(..)`, the hint `wrap them in Story.anyOrder(...)`, and how a real call ended as `{"_tag":"Success","value":...}`. Messages that were the same message in other words now use upstream's words in the library itself (`a policy or projection failed: ...`, `(use returned, failed or died)`), and a failed `provideWith` shows its error as `String(error)`. The shim does not rewrite any report text.

## (e) Unrelated to Story

- DecisionApi.test.ts "plain HTTP takes its input as the body": `ReferenceError: Bun is not defined`. It needs the Bun runtime, and fails the same way on upstream.
- Query.test.ts "pages by cursor, and clamps take to the declared maximum" fails on upstream (version skew between the HEAD test and the beta.88 package). On wasm it passes: the port follows the HEAD test.
## Tests that never reached the runner

These tests pass under IMPL=wasm without calling the shim's story. They exercise upstream only.

The two right-hand columns come from a heuristic read of each test body:

- client and host calls such as `.send(`, `.get(` or `.schedule(`;
- Saga's two "a step that runs again …" tests, which call clients through a helper.

| file | never called the shim's story | body calls clients/hosts directly (`.send`, `.get`, `.schedule`, `.start`, Api clients, ...) | other (model construction checks, Api/CLI wiring, key stores, seam checks) |
| --- | ---: | ---: | ---: |
| Domain/DecisionApi.test.ts | 3 | 1 | 2 |
| Domain/Key.test.ts | 2 | 2 | 0 |
| Domain/Projection.test.ts | 6 | 5 | 1 |
| Domain/Query.test.ts | 12 | 7 | 5 |
| Domain/Rewrite.test.ts | 36 | 35 | 1 |
| Domain/Saga.test.ts | 3 | 3 | 0 |
| Domain/Schedule.test.ts | 10 | 10 | 0 |
| Domain/Story.test.ts | 3 | 2 | 1 |
| Domain/Telemetry.test.ts | 2 | 2 | 0 |
| Domain/Vault.test.ts | 17 | 11 | 6 |
| seam/seam.test.ts | 3 | 0 | 3 |

### Which of them use upstream's InMemory, and what the port's host covers

The port now has a host (the library's `Host`, `src/host/`, and the binding's `createHost` over its
`DynHost`, `wasm/README.md`), but the rig does not route these tests to it, so **the number of tests that
run on the Rust runtime is unchanged: 153**. The rig's only seam is the alias of
`@alchemy.run/domain/Story`; these tests never call `Story.make`. Routing them would mean aliasing
`@alchemy.run/domain/InMemory` as well, which moves every test that uses InMemory at once (no per-test or
per-capability fallback), and upstream's `Platform` contract is not what the port's host is (below).

**Census.** A run of the story suite (IMPL=wasm, the `integration-domain` project, results unchanged) with
the real InMemory wrapped in logging proxies (every call on its `Platform`, on the host `platform.model`
returns, on the stores the host hands out and on the Kernel kits the platform is given), per test. It logged
66 tests. Two of them never called `platform.model`: "Domain rewrites, Durable Objects > a rewrite changes
the events, ..." and Vault's "in a story > the test Vault seals ..." (which runs on the shim). Their entries
are deliveries still running from an earlier test (an in-memory Rewrite test, an in-memory Vault test),
logged under the name of the test running when they ran. One test the proxies could not see uses InMemory too: Vault's "keys in
the in-memory host, under a root key" builds `VaultLive` over `HostKeyStore`, which reads InMemory's
`platform.keys` (a property, not a call). So **65 of the 97 depend on InMemory's Platform**: 64 build a
model on it, 1 keeps its vault's keys in it. The other 32 run on Durable Objects (Rewrite 16, Vault 4), use
other key stores (Vault 6, 2 of them over Durable Objects), are Schema or WebSocket checks (Query 1, Story 1, Telemetry 1), or are the
seam's (3).

Per file, of the tests that never reached the shim: how many use InMemory, which a test in `tests/host/`
now runs on the port's host (read against upstream's body: same scenario, same assertions in substance),
and why the others cannot run on the Rust runtime.

- **Rewrite.test.ts (36): 20 use InMemory; 16 have host mirrors.** The 14 tests of "Domain rewrites, in
  memory" (tests/host/rewrites.rs: `a_rewrite_changes_the_events_the_state_every_view_and_every_projection`,
  `a_rewrite_runs_once_per_id_and_changes_nothing_the_second_time`,
  `a_rewrite_that_breaks_an_invariant_changes_nothing`, `deleting_an_instance_removes_it_from_every_view_and_projection`,
  `a_rewrite_that_moves_an_event_to_another_key_takes_it_from_one_and_gives_it_to_the_other`,
  `deleting_an_instance_empties_the_views_and_projections_built_from_it_alone`,
  `a_rewrite_of_one_instance_folds_a_key_fed_by_hundreds_of_them_again`; tests/host/commands.rs:
  `a_command_sent_again_after_a_rewrite_answers_with_its_events_as_they_are_now`; tests/host/compactions.rs:
  `a_compaction_replaces_the_history_with_its_roll_up_and_hands_over_what_it_removes`,
  `a_view_fed_by_many_instances_keeps_what_it_built_when_one_of_them_compacts`,
  `a_rewrite_after_a_compaction_reaches_the_events_a_view_kept`,
  `a_rewrite_after_a_compaction_that_moves_an_event_takes_the_kept_copy_from_one_key_and_the_roll_up_reaches_the_other`,
  `deleting_an_instance_that_has_compacted_empties_the_views_built_from_it`,
  `an_instance_compacts_by_itself_once_it_holds_more_events_than_its_compaction_allows`) and "Domain rewrites
  and decisions, in memory" (tests/host/decisions.rs
  `a_decision_sent_again_after_a_rewrite_answers_with_its_events_as_they_are_now`). Cannot run on the port:
  the 16 on Durable Objects (the 15 of the two "Durable Objects" describes, and "data stored before them",
  which migrates rows of the Durable Objects sim disk; that platform is not ported); the 4 with a consumer
  behind ("Domain compactions, a consumer behind", the 2 of "Domain rewrites, a consumer behind", "a key
  still reading its history": each stalls a view or a backfill mid-history, and the port's views and
  projections take every commit and every rewrite as it happens, so none is ever behind). "the model" (a
  projection a rewrite reaches without a rewrite handler refuses the model as its handlers are built) has a host
  mirror: tests/host/refusals.rs `refuses_to_build_when_a_projection_a_rewrite_reaches_has_no_rewrite_handler`
  (16 host mirrors).
- **Schedule.test.ts (10): 10 use InMemory; 7 have host mirrors** (tests/host/schedules.rs:
  `an_unscheduled_command_never_fires` (on the host's clock: upstream's waits 20 ms of real time),
  `schedule_returns_the_command_id_and_when_it_is_due_to_cancel_it_by`,
  `unscheduling_a_command_that_ran_fails_with_already_executed`,
  `a_schedules_id_is_its_own_a_command_sent_under_the_same_id_does_not_stop_it`,
  `unscheduling_again_fails_with_already_cancelled_until_it_is_scheduled_again`,
  `unscheduling_an_id_that_was_never_scheduled_fails_with_not_scheduled`,
  `scheduling_again_after_the_command_ran_arms_it_again`). Cannot run: the two "a step that runs again ..."
  (an activity that fails its first attempt and is retried, so its step runs twice: the port has no
  activities and never runs a saga step again), and "a timer that wakes before it is due sleeps again and
  fires" (InMemory's platform clock and its timers' clock are two clocks, and a timer that wakes 1 ms early
  by the platform's must sleep again; a host has one clock, which only its caller moves, so that cannot
  happen; `a_timer_fires_once_the_clock_reaches_it_and_not_before` checks the one-clock edge, not this).
- **Saga.test.ts (3): 3 use InMemory; 1 has a host mirror** ("starting a saga twice runs it once, and its
  client reads the result": tests/host/sagas.rs `starting_a_saga_twice_runs_it_once_and_its_client_reads_the_result`).
  Cannot run: the two "a step that runs again" (upstream's workflow engines replaying a step, on InMemory
  and on Effect Cluster).
- **Query.test.ts (12): 11 use InMemory; 2 have host mirrors, and 1 a mirror in part** (tests/host/refusals.rs:
  `refuses_a_query_that_reads_from_a_projection_the_model_does_not_host` and
  `refuses_a_model_with_a_query_named_like_one_of_its_commands`; in part,
  `refuses_a_model_with_every_query_problem_at_once`, which has four of upstream's five problems: a paged query
  with no `success` cannot be declared, a paged query's row type being fixed). Cannot run: the 4 consistency
  tests ("waits for every receipt it is given", "waits for a view in waitsFor", "judges a caller on the state
  after the write it waits for", "a projection catches up to a client's receipt": `waitsFor`, `atLeast` and
  `caughtUp` waiting, where the port is always caught up after a settle); the Api one and the 3 through
  Foldkit (transport). The twelfth, "a query that reads projections declares ConsistencyTimeout on the wire",
  is a Schema check.
- **Projection.test.ts (6): 6 use InMemory; 1 has a host mirror** ("refuses a second writer for one stream":
  tests/host/refusals.rs `refuses_a_second_writer_for_one_stream`). Cannot run: "batches a key's inputs and
  reads your own write with caughtUp" (projection batching: batch size and `waitMillis`), the 3 waits
  (`waitsFor` through the projection, `caughtUp` over views, `caughtUp` on the story platform), and "serves
  a stream through an Api" (transport, and reading a stream by `list`, `read` and `tail`).
- **Vault.test.ts (17): 7 use InMemory; no host mirror.** The 4 of "in memory" go through the model's
  Api (`clientInProcess`) with upstream's live vault (`VaultLive` over `MemoryKeyStore`), and "keys in the
  in-memory host, under a root key" keeps the keys in InMemory (`HostKeyStore`): the port has neither Apis
  nor a live vault or key store, only the test vault (whose sealing and shredding have story tests,
  tests/vault.rs). "a model with no Vault stores nothing ..." cannot be expressed (the port's runtime always
  has its vault); "a plain value that reaches an event outside a command is never stored" goes through
  `import`, not ported (the port's `Unsealed` has native tests). The other 10: Durable Objects (4), key
  stores other than InMemory's (5, 2 of them over Durable Objects), and a value sealed in server code (1,
  under `VaultLive`).
- **DecisionApi.test.ts (3), Key.test.ts (2), Story.test.ts (3): 3, 2 and 2 use InMemory; none can run.**
  A decision through an Api, the CLI and an agent's tool; a view keyed by a schema read, watched and
  listed (`watch` and `list` are not ported: a host reads one key), and served through an Api; an Api's
  command middleware and its view reads. Apis are upstream's transport and are not ported. Story's third
  is a Schema check.
- **Telemetry.test.ts (2): 1 uses InMemory; it cannot run.** "a batch that merges flows names each flow"
  needs a manual InMemory host whose projection batches inputs from two flows (batching is not ported); "a
  live read carries the caller's span" checks the WebSocket Api client's request.
- **seam.test.ts (3):** checks of the switch itself.

So 27 of the 65 have a mirror that passes on the port's host (`cargo test`, tests/host/): Rewrite 16, Schedule 7,
Saga 1, Query 2, Projection 1; and one more in part (Query's every problem at once); none of them runs in the rig.

**What the rig switch would need.** Aliasing `@alchemy.run/domain/InMemory` to a module over `createHost`
would have to be upstream's `Platform`, for all 65 at once. That contract runs the other way round from
the port's host: upstream's `platform.model` is handed the model's Kernel kits (its `decide`, `evolve`,
`deliver`, `history`, `rewrite`, `rollup`, ... built by upstream's runtime) and must answer with stores
that run them, while the port's host runs its own `decide` and `evolve` from the binding's model
definition. The census counts what the 66 called: on the stores `aggregate.send` (892), `state`, `tail`,
`events`, `rewrite`, `rewriteStatus`, `compact`, `import`, `schedule`, `unschedule`; `view.read` (395),
`receive` (2363), `changes`, `list`, `tail`, `revised`; `projection.receive`, `checkpoints`, `revised`;
`stream.append`, `advance`, `revise`, `read`, `tail`, `list`; `decision.send`; `policy.receive`; and of the
kits `aggregate.handle`, `deliver`, `revise`, `rewrite`, `recall`, `deletes`, `broken`, `record`, `seed`,
`rollup`, `reached`, `view.observe`, `apply`, `deliver`, `history`, `refold`, `revise`, `recall`,
`projection.run`, `history`, `decision.reads`, `decide`, `policy.run`, plus `host.history` (a backfill
plan). Beyond the stores, the switch needs upstream's WorkflowEngine (activities retried, steps replayed),
key stores (`platform.keys` for `HostKeyStore`, behind `VaultLive`), projection batching (batch size and
`waitMillis`), consumers that start behind their history (backfill), `import`, and the Api and `watch`
transports. None of these is ported, so the switch is blocked: at best the 27 mirrored tests could pass on the
port's host, and the other 38 would fail (among them the one mirrored in part: the port has no
`PagedWithoutSuccess` to report).

## Every failing test

**Domain/DecisionApi.test.ts**

- (e) Domain decision through an Api plain HTTP takes its input as the body -- `ReferenceError: Bun is not defined`

