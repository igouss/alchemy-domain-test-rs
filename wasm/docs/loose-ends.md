Up: [wasm/README.md](../README.md)

## Loose ends

- **Verify** (rule search) is not bound: it needs commands as `Action`s, answers per operation, and rules
  over the typed `World`.
- A handler that asks for effects at once and then awaits its own timers or I/O (not `fx`) may park on
  the effects in flight before it asks for the next one: the binding waits for the host to be idle (a
  `setTimeout(0)` tick) only while nothing of the handler is in flight.
- A handler that never asks for another effect and never settles holds the story forever (it is in the
  middle of its turn). There is no timeout. So does a handler that awaits something only another task
  can settle (a JavaScript promise shared by two policies, say): the busy task keeps its turn, and the
  other never runs. Tasks meet through the runtime (commands, state, signals), not through JavaScript.
- The order in which tasks waiting on real calls go on is the order their adapters settle (see 3 above).
- A `check` function that throws fails the step with "does not pass the check"; its error text is lost.
- Beyond the smoke test, the binding is run by upstream's Story suites through `conformance/` (see `conformance/RESULTS.md`).
- A trap straight out of a story's poll (as opposed to one in a call from a callback) has not been
  exercised: `drive`'s conversion of a `WebAssembly.RuntimeError` into a `PANIC` rejection is untested.
