Up: [conformance/docs/results/where-the-logic-runs.md](../where-the-logic-runs.md)

### Decision

| logic | runs in | where |
| --- | --- | --- |
| the instances it reads (`keyOf`) | shim (JS, upstream code) | shim/story/blocks/deciders.ts `decisionDefs` (`keyOf`) |
| reading them, one instance per stream however many slots name it | library (Rust) | src/runtime/decide/decision.rs |
| `decide` (effectful too) | shim (JS, upstream code) | shim/story/blocks/deciders.ts `decisionDefs` (`decide`) |
| what it answered, in order: each event against the command's `events`, a rejection against its `rejects` (`UndeclaredDecision`), and an event not recorded on an instance it read (`UnreadRecord`), each with upstream's text | library (Rust) (`DecisionSpec::events`, `rejects`, `ReadsVal::stray`); the binding hands over an item whose `stream` is none it read as a stray, named by its event's `_tag` | src/runtime/decide/decision.rs `judged`; wasm/src/callbacks/decisions.rs |
| commit order (by stream name), all or none, the receipt's commits | library (Rust) | src/runtime/decide/decision.rs |
| `reply` | shim (JS, upstream code) | shim/story/blocks/deciders.ts `decisionDefs` (`reply`) |

