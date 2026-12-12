Up: [conformance/docs/results/where-the-logic-runs.md](../where-the-logic-runs.md)

### View

| logic | runs in | where |
| --- | --- | --- |
| which events it consumes (a handler by tag or source, or `events`) | binding (Rust) reads the tags; library (Rust) holds them (`ViewSourceSpec::on`) | src/wasm/def/views.rs `ViewDef::on`; src/runtime/deliver/views.rs |
| route-keyed handlers need the same routes in `keyOf` (`UnmatchedRoute`) | binding (Rust) | src/wasm/def/views.rs |
| which `keyOf` function an event goes to (by tag, then source), its routes, the source's id without one | binding (Rust) | src/wasm/callbacks/keys.rs `routed_keys` |
| the `keyOf`, `evolve` and `emit` functions | shim (JS, upstream code) | shim/story/blocks/consumers.ts `viewDefs` |
| folding as events commit, views over views, cycles refused at build | library (Rust) | src/runtime/deliver/views.rs; src/dynamic/model/hosting.rs, checks.rs |
| the events a view declares (`DefinitionError: V emitted ...`) | library (Rust) (`ViewSpec::events`) | src/runtime/deliver/views.rs |
| `View` with a plain-JSON partial, `Emitted` (plain JSON only) | library (Rust) step, binding (JS glue) partial match | src/wasm/steps/reads.rs |
| `View` with anything else | shim (JS, upstream code) | shim/story/steps.ts `stateCheck` |

