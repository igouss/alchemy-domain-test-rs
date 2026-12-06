Up: [conformance/docs/results/where-the-logic-runs.md](../where-the-logic-runs.md)

### Rewrite

| logic | runs in | where |
| --- | --- | --- |
| whether a rewrite is listed; the run id | library (Rust) | src/runtime/rewrite/mod.rs |
| what to do with each stored event (keep, replace, remove) | shim (JS, upstream code) | shim/story/blocks/revisions.ts `rewriteDefs` (`events`) |
| refold, the invariants, gaps in seq, rebuilding views, handing projections what changed, the receipt | library (Rust) | src/runtime/rewrite/mod.rs, revise.rs |
| a replacement event the aggregate does not declare (`UndeclaredEvent`), before it is folded | library (Rust) (`AggregateSpec::events`) | src/runtime/rewrite/mod.rs |

