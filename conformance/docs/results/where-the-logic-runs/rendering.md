Up: [conformance/docs/results/where-the-logic-runs.md](../where-the-logic-runs.md)

### Report rendering

| logic | runs in | where |
| --- | --- | --- |
| the failure: step, reason, the step list, events so far, the order it failed in | library (Rust) | src/story/report.rs |
| how values and terms are written (upstream's `show`, `brief`, `anyOrder(..)`) | binding (Rust) `Dialect`, with `show`/`brief` computed in binding (JS glue) | src/wasm/dialect.rs; src/wasm/runtime.js |
| upstream's `StoryFailure` | shim (JS, upstream code): built from the report's fields as they are; no text is rewritten | shim/Story.ts (`make`) |

