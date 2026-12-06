Up: [conformance/README.md](../README.md)

## How the shim works

`Story.make(Model, { layer, stub })` returns `(...steps) => Effect`. `shim/Story.ts` is the entry the
tests import and holds `make` (2 and 6); the rest is under `shim/story/`, one concern per module:
`model.ts` (1), `run.ts` (one story on the runtime), `session.ts` (what a run's parts share), `host/` (the services of
3, by kind), `layer.ts` (the per-run build of the story's Layer), `blocks/` (4, by kind of block),
`steps.ts` (5), `values.ts` (codecs and handles), `telemetry.ts` (7), `trace.ts`, `notPorted.ts`, `fx.ts` and `wasm.ts`.
Each call:

1. **Reads the model once** (`analyse`): the codecs (`Schema.toCodecJson`, as upstream's kernel
   stores values), which aggregate takes which command, and the blocks the port lacks: views
   of a source outside the model (and policies and projections on a dropped view). A decision's command is routed to the decision: its `keyOf`, `decide`
   (with each instance's `record` made by upstream's `Decision.recorded`, so a recorded event
   names its stream) and `reply` run as user code. Every command passes the events and rejections
   it declares, by tag, and the library judges each decision against them (upstream's `judge`).
2. **Refuses what the port lacks.** A model with any such block is refused: the story dies
   `not ported: the model has blocks the port lacks: ...` before the runtime is called. There is
   no mode that drops such blocks and runs the rest.

3. **Builds the story's Layer** on services the shim implements over the wasm `Fx` of the
   task that runs: aggregate clients (`send`, `schedule`, `get`), decision clients (`send`),
   view hosts (`get`),
   external systems (stubbed ones through `fx.call`; real ones, which the test provides around
   the story, become the binding's adapters), saga clients (`start`), stream hosts (`append` and
   `rewrite`, in either handler, for the input it is handling: each input handed to a handler has a
   sink, and a write with anything else dies with upstream's `ForeignAppend`), and a
   `WorkflowEngine` whose activities run inline and whose waits are the runtime's
   (`fx.wait` for a `DurableDeferred`, `fx.sleep` for a `DurableClock` and for `Effect.sleep`).
   The policies' and projections' handlers and the sagas' workflows come out of that Layer, as
   upstream builds them, and become the binding's `react`, `project` and `run` callbacks. A
   projection's handler gets one input at a time and runs with `runInstantly` (an asynchronous
   one is not ported); what it wrote goes back to the runtime, in order, which checks its `writes`.
4. **Translates the model** to `defineModel`: `decide`/`evolve`/`reply`/`keyOf` call the
   upstream functions on decoded values and encode what they return. An effectful `decide`
   runs with `runInstantly` and the services the story's `provide` steps give.
5. **Translates the steps** to the binding's plain objects (events, commands, rejections and
   replies encoded by their own schemas; `anyOrder`/`inOrder` to `wasm.anyOrder`/`inOrder`;
   a plain-JSON partial state to `partial`, anything else to a `check` that runs upstream's
   partial match; `Story.emitted` to an `Emitted` step; `Story.streamed` to a `Streamed` step with its entries
   encoded; `Story.query` to a `Query` step, its input encoded by the query's `input` fields
   and its answer checked as plain JSON (`rows`, `partial`) or decoded by the query's wire
   schema for a `check`. A query's handler runs with `runInstantly` under the story's provided
   services, and reads views and aggregates (`get`) from what the binding hands it; `Story.died` to `Returned` with
   `{_tag: "Died"}`; `Story.advance`'s duration to milliseconds, or as given when it is not
   one) and calls `runStory`. Codecs mark upstream's `Redacted` values `{"~redacted": json}`,
   so the runtime compares them by value and prints `<redacted>`. Views are translated with
   their `from` (aggregates and views), `initial` (only for a stateful view), `events`, and
   `keyOf`/`evolve`/`emit` wrapped to decode and encode around upstream's own functions.
   Policies and projections give their `keyOf` the same way: which function an event goes to
   (by tag, then by source name, else the source's id) and its routes are the binding's, as
   upstream's `keyRoute` picks them. Aggregates give their `events`: the binding fails the
   story when an instance records any other.
6. **Maps the outcome**: `{ok: true}` succeeds; a failure becomes upstream's `StoryFailure`
   with the Rust report's `step`, `reason`, `message`, `steps`, `events` and `order`,
   word for word. The Rust report reads as upstream's where it can because the binding gives
   the library an upstream `Dialect`, never because the shim rewrites it. `NOT_PORTED` from the binding, or any "not ported" feature met in any
   explored order (even one a handler caught), makes the story die `not ported: <feature>`.
7. **Forwards the runtime's telemetry** (`story/telemetry.ts`). `runStory` gets a `tracer` (when the
   story fiber traces: `References.TracerEnabled`) and a `meter`. Each span the Rust runtime starts
   becomes a span of the story fiber's tracer (`Effect.tracer`), made with `tracer.span`: its name,
   kind, attributes, links and outcome as the runtime gives them, its parent (and each link's span) the
   span object the runtime named by that id: one it started in this story, the span the story fiber
   runs in (passed as `parentSpan`, so a story's sends continue the test's span as upstream's do), or a
   handler's own span registered as the handler asked for an effect in it; times are the story's
   clock in nanoseconds; it ends with an `Exit` (success, a failure, a defect, or an interruption for
   what was still open when the run ended). The handler's Effect runs with the runtime's span as its
   current span (`Effect.withParentSpan`, given the span the binding hands it: `cx.span` to `decide`
   and a query, `fx.span` to a policy), so `Effect.annotateCurrentSpan` lands on the engine's span, as
   upstream's does. A handler that opens a span of its own around a client's call (`Effect.withSpan`)
   makes its requests through `fx.within` with that span (registered with the story's telemetry, so the
   runtime's span is that span object's child), so what it sends continues that span. Each metric update
   goes to upstream's metric of that name, found among `Domain.Telemetry`'s exports by its id, with
   `Metric.update(Metric.withAttributes(metric, attributes), value)` in the story fiber's context, so
   `Metric.value` in the test body sees it. The shim invents no span, attribute or metric. Upstream
   instruments a saga run and a real external system's calls inside their Layers (`observeRun`,
   `observeOps`), which the shim runs: it declares its sagas `observesRuns` and its adapters
   `observesCalls`, so the runtime records neither and hands over what those Layers trace with: a run's
   `cause`, which goes into its payload as upstream's `__cause` (blocks/sagas.ts), and the span of the
   task making a call, which the adapter's call runs in (host/externals.ts).

What the shim cannot express dies `not ported: <feature>` (for example a projection handler that
waits on something asynchronous, a stream read outside a story step). A view read `atLeast` a write is a plain read: the
Rust runtime folds views when events commit, so a write with a receipt is already in them. There is no
fallback to upstream's runner and nothing keyed on test names.

The helpers `decidedAt`, `settle`, `rejectionTag`, `runInstantly` and `targetId` (from
`@alchemy.run/domain/internal`) and `ExternalSystemSchemaError` are imported by path from
`node_modules/@alchemy.run/domain/lib`, because the package's exports map hides them.

The story's Layer is built per run, as upstream builds it per explored order: the shim hands
`defineModel` a `build` that builds the Layer (on a workflow engine of the run's own, which its
sagas register with) and a `release` that closes its scope, and the binding calls them once
per order the Rust runtime explores, passing each handler callback its run's build. A Layer
that builds asynchronously is not ported (a run's handlers are built inside the runtime's
synchronous step). What upstream reads from a build as it builds the model (whether a
projection's implementation has a `rewrite` handler, a query's `take`) the binding reads
from each run's build too: a projection's `followsRewrites(run)` and a paged query's
`take(run)` look them up in that run's Layer, so the shim never builds a Layer outside a run.

### Trace

With `CONFORMANCE_TRACE=<file>` (report.mjs sets it), every story appends a JSON line:
`file`, `test`, `outcome` (`passed`, `failed`, `not-ported` or `error`), `ranWasm` (the
Rust runtime ran it), `removed` (the model's blocks the port lacks), `detail` (a failure's
reason, an error's message, or the not-ported feature; a step or option the binding refuses names itself there), `order` (for a failure) and
`overlappingRequests` (requests a handler made while another of its requests was in flight;
the binding performs them together). A passing test with no line where `ranWasm` is true
never touched the runner. `RESULTS.md` was written from these files and the JSON reports; its (b)/(c)/(d)/(e)
classification was assigned by hand (it says which), there is no script that regenerates it.

