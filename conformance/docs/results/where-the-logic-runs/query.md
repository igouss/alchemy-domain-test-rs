Up: [conformance/docs/results/where-the-logic-runs.md](../where-the-logic-runs.md)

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

