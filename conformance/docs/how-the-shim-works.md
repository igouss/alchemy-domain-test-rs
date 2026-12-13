Up: [conformance/README.md](../README.md)

## How the shim works

`shim/Story.ts` exports what the tests import from `@alchemy.run/domain/Story`: `Story`, upstream's step
constructors with `make` replaced (some test files destructure them), and upstream's types and `StoryFailure`.
`Story.make(Model, { layer, stub })` returns `(...steps) => Effect`, and each call:

1. **Reads the model once**: the codecs (`Schema.toCodecJson`, as upstream's kernel stores values), which aggregate
   or decision takes which command, and the blocks the port lacks (a view of a source outside the model, and the
   policies and projections on such a view). A decision's `keyOf`, `decide` and `reply` run as user code, its
   `record` made by upstream's `Decision.recorded`.
2. **Refuses what the port lacks**: a model with such a block dies `not ported: the model has blocks the port
   lacks: ...` before the runtime is called. No mode drops them and runs the rest.
3. **Builds the story's Layer per run**, as upstream builds it per explored order, on services the shim implements
   over the wasm `Fx` of the task that runs: aggregate and decision clients, view hosts, external systems (stubbed
   ones through `fx.call`; real ones, provided around the story by the test, become the binding's adapters), saga
   clients, stream hosts, and a `WorkflowEngine` whose activities run inline and whose waits are the runtime's. The
   policies' and projections' handlers and the sagas' workflows come out of that Layer, as upstream builds them, and
   become the binding's callbacks. The binding calls `build` and `release` once per order the Rust runtime
   explores, and reads what upstream reads from a build (a projection's `rewrite` handler and batch, a query's `take`) from
   that run's Layer, so the shim never builds a Layer outside a run.
4. **Translates the model** to `defineModel`: each callback calls upstream's function on decoded values and encodes
   what it returns; an effectful one runs with `runInstantly` and the story's provided services.
5. **Translates the steps** to the binding's objects, each value encoded by its own schema, a plain-JSON partial
   state to `partial` and anything else to a `check` that runs upstream's partial match, and calls `runStory`.
   Upstream's `Redacted` values are marked `{"~redacted": json}`, so the runtime compares them by value and prints
   `<redacted>`.
6. **Maps the outcome**: a failure becomes upstream's `StoryFailure` with the Rust report's fields word for word.
   The report reads as upstream's where it can because the binding gives the library an upstream `Dialect`, never
   because the shim rewrites it. Any "not ported" feature met in any explored order, even one a handler caught,
   makes the story die `not ported: <feature>`.
7. **Forwards the runtime's telemetry** to the story fiber's tracer and to upstream's metrics, inventing no span,
   attribute or metric: each span the runtime starts becomes a span of `Effect.tracer`, parented as the runtime
   names it; the handler's Effect runs with the runtime's span as its current span, so `Effect.annotateCurrentSpan`
   lands on the engine's span, as upstream's does; and each metric update goes to upstream's metric of that name.
   Upstream instruments a saga run and a real external system's calls inside their Layers, which the shim runs, so
   it declares its sagas `observesRuns` and its adapters `observesCalls` and the runtime records neither.

What the shim cannot express dies `not ported: <feature>` (a projection handler that waits on something
asynchronous, a Layer that builds asynchronously, a stream read outside a story step). A view read `atLeast` a
write is a plain read: the Rust runtime folds views as events commit. There is no fallback to upstream's runner and
nothing keyed on test names.

The helpers `decidedAt`, `settle`, `rejectionTag`, `runInstantly` and `targetId`, and `ExternalSystemSchemaError`,
are imported by path from `node_modules/@alchemy.run/domain/lib`, because the package's exports map hides them.

### Trace

With `CONFORMANCE_TRACE=<file>` (report.mjs sets it), every story appends a JSON line: `file`, `test`, `outcome`
(`passed`, `failed`, `not-ported` or `error`), `ranWasm`, `removed` (the model's blocks the port lacks),
`detail`, `order` and `overlappingRequests` (requests a handler made while another was in flight). A passing test
with no line where `ranWasm` is true never touched the runner. RESULTS.md was written from these files and the
JSON reports; its (b)/(c)/(d)/(e) classification was assigned by hand, and no script regenerates it.
