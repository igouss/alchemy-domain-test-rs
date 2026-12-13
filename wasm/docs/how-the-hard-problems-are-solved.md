Up: [wasm/README.md](../README.md)

## How the hard problems are solved

### A host of the library's dynamic layer

The library's runtime, story runner and explorer work on its erased layer, where values are `Val`s, blocks are
named by `Name`s, and a model is a `ModelSpec` of specs whose closures the runtime calls. A typed model lowers into
it; the binding builds one directly from the definition, one spec per block it declares, whose closures call the
block's JavaScript callbacks. It uses none of the library's typed traits, only the erased layer, so a JavaScript
model is held to the same definition checks and runs on the same story runner as a typed one.

A callback that throws, or answers what it may not, returns a `Fault` carrying the binding's coded error: the
runtime keeps the first fault and halts the run, and `runStory` rejects with it. What upstream takes as a defect
(a handler of a policy, saga, projection or query, an archive, or an adapter that throws) stays a defect.

Each run of the model (each order a story explores) calls the definition's `build()` once, keeps what it made in
the run's `Resources` for the run's handlers, and hands it to `release` when the run ends.

### Values: JSON, compared as JSON, shown as upstream shows it

Every value the binding gives the runtime is a `JsVal`: its JSON text and its `_tag`, and its two shown forms once a
report first asks for them. `PartialEq` compares the text, as upstream's `show(a) === show(b)`; the `Upstream`
dialect writes each value a report shows as upstream's `show` or `brief`. Upstream matches a state, a view key and
a call's arguments partially; `PartialEq` stays exact and symmetric, and the partial match is a check the steps hand
to the library.

A sealed value is upstream's `{subject, box}`: its box is `plain.<json>` until a command carries it in, and
`clear.<json>` once the story's vault (upstream's `VaultTest`) has sealed it. A value's `Message` visit walks its
JSON for every such object, as upstream's `findPlain` does, so the library seals a JavaScript command, and refuses
to store a plain value in an event, through the same code as a Rust one. The prefixes are the binding's edge only:
the library holds how a value is held as a type.

### Async handlers, and orders that JavaScript timing cannot change

A Rust policy is a future that pauses at each effect: `cx.send` yields its turn, the driver picks which ready task
runs next, and the explorer replays every order that can matter. A JavaScript handler cannot be polled: it is a
promise chain that asks for effects. So a JavaScript policy or saga is a Rust future that starts the handler with an
`Fx`, then loops: take every request it queued, perform them together through `Effects`, each inside the task so
the runtime sees what it touches, settle the promises of those that ended, repeat; and end when the handler's
promise settles.

Between two requests the handler's promise chain has not run yet: it runs only once the wasm call returns. Read as
"waiting on the outside world", that `Pending` would let another task run in the middle of this one's turn, and
how many microtasks or timers the handler waits for would decide the order. So a task in the middle of its turn
that waits for its host says so (`Note::Busy`): the driver polls a busy task before anything else and the story
waits while it stays busy. A JavaScript task's turns so end exactly where a Rust task's would, at its effects, and
the orders explored do not depend on timing. Rust tasks never hold. With effects in flight the handler may be
waiting on them alone, so after it last ran the task holds only until the host is idle (a `setTimeout(0)` tick),
then waits on those effects. `a_task_waiting_on_its_host_keeps_its_turn` (`src/runtime/drive.rs`) and the smoke
test's `races.mjs` pin this. <!-- test: src/runtime/drive.rs::tests::a_task_waiting_on_its_host_keeps_its_turn -->

Real calls stay what they are for a Rust adapter: the task waits on the outside world and the others go on, so when
two tasks wait on real calls at once, the one whose adapter settles first goes on first, by wall-clock time, and
that order is not explored. Upstream waits for every observed call in flight before it goes on.

`Scenario::run` is async, and `check()`'s thread-parking `block_on` cannot work on wasm. A run is polled by
`drive` in `src/wasm/runtime.js`, at the start and again on each wake, as a microtask, not by
`wasm-bindgen-futures`: so a panic, which traps out of `poll`, rejects the story's promise instead of leaving it
pending forever.

### What the port does not have, and panics

What the port lacks is refused, never passed over: `defineModel` throws `NOT_PORTED` for a model's `apis`, and
`runStory` rejects `NOT_PORTED` for the `Probe` and `Loose` steps and `options.host`. The binding's `Rewrite` and
`Compact` steps take no `quiet`, so the conformance shim refuses upstream's `quietly` itself; it is
upstream-internal, used only by its `Verify`.

A panic hook records the panic's message. A panic traps: out of a story's poll, `drive` rejects the story with
`PANIC`; inside a call from a JavaScript callback back into the module, the callback's caller may catch the trap, so
every export and every poll checks whether a panic happened and fails with it. The module is not usable after a
panic, as Rust state may be half-updated: every later call throws `PANIC`; load a fresh instance.
