Up: [wasm/README.md](../README.md)

## Loose ends

- **Verify** is not bound: it needs commands as actions, answers per operation, and rules over the typed `World`.
- A handler that asks for effects at once and then awaits its own timers or I/O (not `fx`) may park on the
  effects in flight before it asks for the next one: the binding waits for the host to be idle only while nothing
  of the handler is in flight.
- A handler that never asks for another effect and never settles holds the story forever, as does one that awaits
  what only another task can settle (a promise shared by two policies): the busy task keeps its turn, and the
  other never runs. Tasks meet through the runtime (commands, state, signals), not through JavaScript. There is no
  timeout.
- Tasks waiting on real calls go on in the order their adapters settle ([Async
  handlers](how-the-hard-problems-are-solved.md#async-handlers-and-orders-that-javascript-timing-cannot-change)).
- A `check` function that throws fails the step with "does not pass the check"; its error text is lost.
- A trap straight out of a story's poll, as opposed to one in a call from a callback, has not been exercised:
  `drive`'s conversion of a `WebAssembly.RuntimeError` into a `PANIC` rejection is untested.
