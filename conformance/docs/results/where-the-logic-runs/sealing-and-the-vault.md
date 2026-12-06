Up: [conformance/docs/results/where-the-logic-runs.md](../where-the-logic-runs.md)

### Sealing and the vault

| logic | runs in | where |
| --- | --- | --- |
| sealing every plain sealed value a command carries as it arrives (and as it is scheduled): upstream's `settle` (Model.ts, over `Vault.settle`) | library (Rust), through the value's `Message::seal`; for a JavaScript value the binding (Rust) walks its JSON for `{subject, box}` (upstream's `findPlain`) and seals each with the library's `Seal` | src/runtime/decide/mod.rs `resolve`, client/schedules.rs; wasm/src/value.rs, sealed.rs |
| an event that holds a plain value is never stored (`Unsealed`, upstream's text): a commit (a command's, a decision's, a `Given`), a rewrite's replacement, a roll-up, a view's emitted event, a projection's append or replacement | library (Rust), through the value's `Message::unsealed` (the same JSON walk for a JavaScript value) | src/vault.rs `Unsealed`; src/dynamic/aggregate.rs `stores`; src/runtime/inner.rs, decide/, rewrite/, deliver/ |
| the test vault: opening, shredding, a subject sealed again staying shredded | library (Rust) | src/vault.rs |
| the `Vault` service user code calls (`seal`, `open`) and the schema of the value | shim (JS, upstream code), through `fx.seal`/`fx.open` to the library | shim/story/host/vault.ts |
| `Vault.settle` (upstream's internal: one value still plain sealed, one sealed kept) | library (Rust), `Effects::settle`, the same `Message::seal` the runtime seals a command with; the shim's `settle` calls it through `fx.settle` | src/runtime/effects/mod.rs; wasm/src/task/fx.rs; shim/story/host/vault.ts |

Differences: `Unsealed` is rendered as an undeclared event is (see the Aggregate table's Differences): a story's own step fails with it (`When: Unsealed: ...`, `Given:`, `Rewrite:`, `Compact:`), a `StoryFailure` at that step, where upstream's Kernel `Effect.die`s with it as it encodes the event, the defect escapes the step's `Effect.result`, and the story's Effect dies with it, with no `StoryFailure`; a policy, saga or projection dies with it, as upstream's does. `VaultMissing` cannot arise: a story always has its vault. No upstream Story test asserts `Unsealed`: Vault.test.ts's one (`import` of an event holding a plain value) runs upstream's own model client, never the port (it is not in the wasm trace; `import` is not ported).

