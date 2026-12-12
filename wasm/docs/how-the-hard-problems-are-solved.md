Up: [wasm/README.md](../README.md)

## How the hard problems are solved

### Sealed values

A sealed value is upstream's `{subject, box}`: its box is `plain.<json>` until a command carries it in, and
`clear.<json>` once the story's vault (upstream's `VaultTest`) has sealed it. A value's `Message` visit is a walk
of its JSON for every `{subject, box}` object (exactly those two string fields, as upstream's `findPlain` reads
them): the library's runtime seals each command through it as it arrives, as it does a Rust one, and each
`plain.` box goes through the library's `Seal` and becomes `clear.`. An event that still holds a `plain.` box is
never stored (upstream's `Unsealed`): the library checks it through the same walk. Opening reads
the box into the library's `Sealed` and opens it with the story's vault (`src/wasm/sealed.rs`). The prefixes are the
binding's edge only: the library holds how a value is held as a type.

### 1. A host of the library's dynamic layer

The library's runtime, story runner and explorer work on its dynamic layer (`alchemy_domain_test::dynamic`):
values are `Val`s, blocks are named by `Name`s, and a model is a `ModelSpec` of specs whose closures the
runtime calls. A typed Rust model lowers into it; the binding builds one directly from the definition
(`src/wasm/spec/`, a file per kind of block, as `src/wasm/def/` reads them): an `AggregateSpec` (with a `CommandSpec` per command it lists), `ViewSpec`,
`PolicySpec`, `ProjectionSpec`, `StreamSpec`, `DecisionSpec`, `QuerySpec`, `SagaSpec`, `RewriteSpec`,
`CompactionSpec` or `OperationSpec` per block, named as the definition names it, with a source spec per
source it reads, and closures that call the block's JavaScript callbacks (`src/wasm/callbacks/`,
`src/wasm/task/`) with the definition they hold. So a model has as many blocks of each kind as it
declares. A view without `initial` keeps `null` as each key's state; a view that folds no source is not
declared (nothing reaches it).

Every event, state, command, rejection, reply and answer the binding gives the runtime is a `JsVal`. A
command's `_tag` names it: the runtime finds the aggregate command or the decision that decides it by its
tag, and calls the `target` of the aggregate's `CommandSpec` (the aggregate's `keyOf`) or the `reads` of
the `DecisionSpec` (the decision's `keyOf`, which its `decide` and `reply` call again for the names it
reads by, as upstream's Kernel does) as it routes the command. A source a view, policy or projection
names is the view of that name, or else the aggregate of it; the library's definition checks refuse one
the model does not have, and a decision's read of an aggregate it does not have.

A callback that throws, or answers what it may not, returns a `Fault` whose payload is the binding's coded
error (`CALLBACK` or `INVALID`) and whose message is that error's description: the runtime keeps the first
fault and halts the run, and `runStory` rejects with the error. What upstream takes as a defect stays a
defect: a policy's or saga's handler that throws or rejects, a projection's handler, an archive, a query's
handler, an adapter that throws or rejects.

Each run of the model (each order a story explores) calls the definition's `build()` once as it builds its
handlers: the handle lives in the run's `Resources`, its policies, projections, queries, sagas and
compactions take it from there, and the run hands it to `release` when it ends (`Resources::on_release`). A
`build` or `release` that throws halts the run with a `CALLBACK` error.

A story's steps become a `DynScenario` (`src/wasm/steps/`, a file per family of steps), run on a `Story` configured with
its stubs, its adapters and the `Upstream` dialect. Policies and sagas act through `Effects` by name.
The binding uses none of the library's typed traits: only the public `dynamic` API, which any host can use.

### 2. The value wrapper: JSON, compared as JSON, shown as upstream shows it

`JsVal` (`src/wasm/value.rs`) is the type of every event, command payload, rejection, reply and answer. It
keeps the JSON text and the `_tag`, and its two shown forms once a report first asks for them: `Clone` is cheap, `PartialEq` compares the JSON
text (upstream's `show(a) === show(b)`). `JsVal::show` writes upstream's `show` (redacted JSON, also its `Debug`)
and `JsVal::brief` upstream's `brief` (computed in `src/wasm/runtime.js`); its `Message::tag` is the `_tag`. The
library hands the `Upstream` dialect each value a report shows, as a `Val`, and the dialect writes the form each place wants. Upstream compares a state or a view key partially and a call's
arguments partially: `PartialEq` stays exact and symmetric, and the partial match (upstream's algorithm,
in `src/wasm/runtime.js`) is a `Check::matching` the steps, the `call` step's too, hand to the library.

### 3. Async handlers, and orders that JavaScript timing cannot change

A Rust policy is a future that pauses at each effect: `cx.send` yields its turn (`Note::Yielded`), and
the driver picks which ready task runs next; the explorer replays every order that can matter. A
JavaScript handler cannot be polled: it is a promise chain that asks for effects. In `src/wasm/task/`
(`turn.rs`), a JavaScript policy or saga is a Rust future that starts the handler with an `Fx`, then loops: take every
request from its queue, perform them together through the library's `Effects` by name (each a future polled once
per poll of the task, inside it, so the runtime sees what it touches and which task runs, and their
pauses merge as the library's `all` does), settle the promises of those that ended, repeat; and when the
handler's promise settles, end (or die).

Between two requests the handler's promise chain has not run yet: it runs only once the wasm call
returns. Left to the library as it was, the task would return `Pending` with no note, which `drive` reads
as "waiting on the outside world" (`TaskState::External`), and it would run the other ready tasks first:
another task would run in the middle of this one's turn, and how many microtasks or timers the handler
waits for would decide the order. So the library got `Note::Busy`: a task that is in the middle of its
turn and waits for its host says so (`Effects::hold`), becomes `TaskState::Busy`, and `drive` polls a busy
task before anything else and returns `Pending` (the story waits) while it stays busy, without asking the
scheduler anything. The task wakes the story when its handler asks for the next effect or ends. So a
JavaScript task's turns end exactly where a Rust task's would, at its effects, and the orders explored do
not depend on timing. Rust tasks never hold, so nothing changes for them.

With effects in flight the handler may be waiting on them and nothing else, and holding the turn would
stall the story. So after the handler last ran (it started, or a promise of it settled) the task holds
until the host is idle, a `setTimeout(0)` tick after everything the handler queued, and then, if it asked
for nothing more, waits on its effects in flight with the notes they paused with (`Note::merge`: a death
wins, then a yield, then a hold, then the earliest wake-up). With nothing in flight it holds, as before,
until the handler asks for something or ends.

`src/runtime/drive.rs`'s test `a_task_waiting_on_its_host_keeps_its_turn` checks this in Rust: a policy
that holds three times before and after its command explores the same two orders, with the same steps in
each, as one that does not; with `Busy` read as `External` it explores one order, with the other policy
run in the middle of its turn. The smoke test checks it from JavaScript (`wasm/smoke/races.mjs`): a policy that awaits a 5 ms timer
before and after its command still runs in both orders (with the old behaviour, built and run once to
check, it ran in one).

Real calls are the library's `External` case and stay so: an adapter's promise is awaited as a future
(`Settled`), the task waits on the outside world, and the others go on, as the library does for a Rust
adapter. So, as with Rust adapters, when two tasks wait on real calls at once, the one whose adapter
settles first goes on first: that order follows wall-clock time and is not explored. Upstream waits for
every observed call in flight before it goes on; the port's driver does not (an ad hoc check: two policies
each awaiting a real call, then writing one stream, committed `A,B` with adapter delays 0/30 ms and `B,A`
with 30/0 ms, one order each).

`Scenario::run` is an async function; `check()`'s thread-parking `block_on` cannot work on wasm. The binding
does not use `wasm-bindgen-futures`: a run (a `Driven`, as a host's `settle` and `result` are) is polled by
`drive` in `src/wasm/runtime.js`, once at the start and again on each wake (as a microtask). That keeps a panic
from leaving the story's promise pending forever: a trap out of `poll` rejects it.

### 4. What the port does not have, and panics

`defineModel` throws `NOT_PORTED` for upstream blocks the port lacks: a model's `apis`. `runStory` rejects `NOT_PORTED` for the
`Probe` and `Loose` steps and for `options.host`. Nothing unported that the binding reads passes silently;
it does not read a `quiet` field on a `Rewrite` or `Compact` step (the library's story has `quietly()`, the
binding's steps do not), so the shim refuses upstream's `quietly` itself (see the step table above). It is
upstream-internal (`@internal` in Story.ts), and only Verify uses it, through upstream's own Story.

A panic hook records the panic's message. A panic traps: out of a story's poll, `drive` rejects the story
with `code: "PANIC"` and the message; inside a call from a JavaScript callback back into the module, the
callback's caller may catch the trap, so `defineModel`, `runStory`, `createHost`, every host method and every poll check whether a panic
happened and fail with it. The module is not usable after a panic (Rust state may be half-updated): every later
call throws `PANIC`; load a fresh instance.

