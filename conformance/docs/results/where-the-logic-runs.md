Up: [conformance/RESULTS.md](../../RESULTS.md)

## Where the logic runs, per block kind

When upstream's tests run on wasm, three things run code:

- **The library (Rust):** `alchemy_domain_test`, through its public `dynamic` layer (the runtime, the story runner, the report).
- **The binding:** `src/wasm` (Rust), which builds a `ModelSpec` from the JavaScript definition and calls its functions. Its JavaScript glue is `src/wasm/runtime.js`, which holds upstream's partial match and `brief`.
- **The shim:** `conformance/shim/Story.ts` and the modules under `conformance/shim/story/`, which translate upstream's model and steps, and run upstream's own code (the model's functions, its Schemas, the handlers built from the story's Layer, and a few of its internal helpers).

"Runs in" names where the judgement is made. A JavaScript function the library calls is the shim's, even when the library decides when to call it.

### Contents

- [Aggregate](where-the-logic-runs/aggregate.md)
- [Command](where-the-logic-runs/command.md)
- [Decision](where-the-logic-runs/decision.md)
- [View](where-the-logic-runs/view.md)
- [Policy](where-the-logic-runs/policy.md)
- [Projection](where-the-logic-runs/projection.md)
- [Stream](where-the-logic-runs/stream.md)
- [Query](where-the-logic-runs/query.md)
- [Saga](where-the-logic-runs/saga.md)
- [Signal](where-the-logic-runs/signal.md)
- [Operation (external systems)](where-the-logic-runs/operation.md)
- [Rewrite](where-the-logic-runs/rewrite.md)
- [Compaction](where-the-logic-runs/compaction.md)
- [Services and middleware](where-the-logic-runs/services-and-middleware.md)
- [Sealing and the vault](where-the-logic-runs/sealing-and-the-vault.md)
- [Telemetry](where-the-logic-runs/telemetry.md)
- [Time and the clock](where-the-logic-runs/time-and-the-clock.md)
- [Report rendering](where-the-logic-runs/rendering.md)
