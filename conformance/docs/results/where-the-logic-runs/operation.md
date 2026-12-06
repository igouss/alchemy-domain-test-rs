Up: [conformance/docs/results/where-the-logic-runs.md](../where-the-logic-runs.md)

### Operation (external systems)

| logic | runs in | where |
| --- | --- | --- |
| declared operations; a call to another dies | library (Rust) (`ModelSpec::operation`) | src/runtime/effects/calls.rs |
| stubs, pending calls in order, `call_as` tags, `Answer`, `Returned` | library (Rust) | src/story/run/calls.rs |
| `Call` with plain-JSON arguments | library (Rust) step, binding (JS glue) partial match (routed from the shim in this run) | wasm/src/steps/calls.rs |
| `Call` with anything else | shim (JS, upstream code): upstream's partial | shim/story/steps.ts |
| adapters | JS (the story's options), awaited by binding (Rust) as a real call | wasm/src/task/calls.rs `adapt` |
| arguments the operation's schema rejects (`ExternalSystemSchemaError`) | shim (JS, upstream code) | shim/story/host/externals.ts |

