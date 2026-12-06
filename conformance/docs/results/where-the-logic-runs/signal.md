Up: [conformance/docs/results/where-the-logic-runs.md](../where-the-logic-runs.md)

### Signal

| logic | runs in | where |
| --- | --- | --- |
| the `Signal` step, delivering to a run that waits or will wait, a signal racing the wait | library (Rust) | src/runtime/effects/sagas.rs; src/story/run/sagas.rs |
| encoding the value | shim (JS, upstream code) | shim/story/steps.ts (`Signal`), host/sagas.ts (`signal`) |

