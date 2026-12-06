Up: [conformance/docs/results/where-the-logic-runs.md](../where-the-logic-runs.md)

### Policy

| logic | runs in | where |
| --- | --- | --- |
| which events it reacts to (`on` tags; `reactsTo`), and each `on` tag one of its sources emits (`NoEmitter`) | library (Rust) (`PolicySourceSpec::on`); `reactsTo` is JS | src/runtime/deliver/policies.rs; src/dynamic/model/checks.rs `no_emitters`; wasm/src/callbacks/policies.rs `reacting` |
| which `keyOf` function a trigger goes to, its routes, the source's id without one | binding (Rust) (routed from the shim in this run) | wasm/src/callbacks/policies.rs `policy_keys` |
| the `keyOf` functions | shim (JS, upstream code) | shim/story/blocks/consumers.ts `keyedBy` |
| one trigger per key at a time, turns, every order that can matter | library (Rust) | src/runtime/drive.rs, access.rs |
| the handler, built per run from the story's Layer | shim (JS, upstream code); each effect it asks for is performed by binding (Rust) through `Effects` by name | shim/story/layer.ts `buildRun`, blocks/consumers.ts `policyDefs` (`react`); wasm/src/task/ |

