Up: [conformance/docs/results/where-the-logic-runs.md](../where-the-logic-runs.md)

### Compaction

| logic | runs in | where |
| --- | --- | --- |
| `rollup` | shim (JS, upstream code) | shim/story/blocks/revisions.ts `compactionDefs` (`rollup`) |
| folding it back (`CompactionLossy`), committing it, removing what it replaces | library (Rust) | src/runtime/rewrite/compact.rs |
| `archive` (the handler from the story's Layer) | shim (JS, upstream code) | shim/story/blocks/revisions.ts `compactionDefs` (`archive`) |

