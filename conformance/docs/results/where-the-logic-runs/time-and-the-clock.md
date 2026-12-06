Up: [conformance/docs/results/where-the-logic-runs.md](../where-the-logic-runs.md)

### Time and the clock

| logic | runs in | where |
| --- | --- | --- |
| the story's clock; `Clock` and `Advance`; a time that is not one, a step back | library (Rust) (`ClockAt`, `Advance`), parsed by binding (Rust) | src/story/dyn_scenario/environment.rs; wasm/src/steps/environment.rs |
| a `DateTime` or a `Duration` to milliseconds | shim (JS, upstream code) | shim/story/steps.ts `Clock`, `Advance` |
| what is due (schedules, sleeps, wait timeouts) | library (Rust) | src/runtime/effects/commands.rs, effects/sagas.rs, drive.rs |
| the `Clock` Effect code reads (`decide`'s `now`, a saga's clock) | shim (JS, upstream code), set from the `now` the binding passes | shim/story/session.ts `time`, blocks/sagas.ts `sagaClock` |

