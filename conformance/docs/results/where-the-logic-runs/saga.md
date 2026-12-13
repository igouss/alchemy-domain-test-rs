Up: [conformance/docs/results/where-the-logic-runs.md](../where-the-logic-runs.md)

### Saga

| logic | runs in | where |
| --- | --- | --- |
| the workflow and its activities | shim (JS, upstream code) (upstream's workflow on the shim's `WorkflowEngine`) | shim/story/blocks/sagas.ts `sagaDefs`, session.ts `runEffect`; host/sagas.ts `workflowEngine` |
| each effect it asks for (send, call, sleep, wait, start) | binding (Rust) through `Effects` by name | src/wasm/task/ |
| starting once per key, `status`, `result`, the `Saga` step | library (Rust) | src/runtime/effects/sagas.rs; src/story/run/sagas.rs |
| sleeps (`DurableClock`) and waits with a timeout, on the story's clock | library (Rust) | src/runtime/effects/sagas.rs |
| `run.interrupt`: marking the run, waking it where it waits, each wait answering `Interrupted`, `Interrupted` status (a death, then a rejection, outranks it), a waiter of its result interrupted with it | library (Rust) | src/runtime/inner.rs `interrupt`, `end_run`; src/runtime/effects/sagas.rs, calls.rs; src/runtime/drive.rs |
| stopping the workflow where it waits, its compensations, ending interrupted | shim (JS, upstream code): a wait that rejects `INTERRUPTED` marks the run's workflow instance and interrupts the fiber, as upstream's engine does; an interrupt-only exit ends with `fx.interrupted()`. Upstream's `withCompensation` is a finalizer of the workflow's own scope (effect's Workflow.ts), so its compensations run inside the Effect fiber; the library's (`Effects::compensate`, src/runtime/effects/sagas.rs) are for sagas written against the library, and the binding registers none | shim/story/fx.ts `fxAwait`; shim/story/blocks/sagas.ts, consumers.ts; host/sagas.ts `interrupt` |

A run that dies keeps the value it died with (T3): the library's `Defect` carries it (`Defect::with_value`) beside its text, and the binding's is the value JavaScript threw or rejected with, the `JsValue` itself (src/wasm/js.rs `died`). `fx.status` and the host's `deaths()` answer `{_tag: "Died", defect}` with that value, a task awaiting `fx.result` dies with the run's own defect (upstream's `Run.result`), and a `Saga` step with a `defect` compares `String(defect)`, as upstream's `statusJson` does.

