Up: [wasm/docs/the-api.md](../the-api.md)

### `createHost(model, options)`: a model outside a story

A `Host` is the library's `Host` (the root README, "Running a model outside a story"), by its by-name
methods: the model `defineModel` built, run on the same runtime and the same operations a story's steps
use, driven by its caller (a server, a REPL, a test that is not a story). Upstream's `InMemory` platform
with its `Control`, minus its real-clock mode: the host's clock moves only when its caller moves it.

`options`: `{ adapters?, tracer?, meter?, parentSpan?, telemetry?: { views? }, services?: { key: value }, start? }`.
`adapters`, `tracer`, `meter` and `parentSpan` are `runStory`'s (observing adapters too); `telemetry.views: false`
(upstream's, as a model is hosted) leaves out each view's fold span (`Domain.view V`), and anything but a boolean
throws `INVALID`. `services` are given to every
call, as a `Provide` step's are; `start` is when the clock starts (epoch millis or an RFC 3339 string;
2026-01-01T00:00:00Z without it). A host has no stubs: `stub` throws `INVALID`, and a call to an operation
without an adapter dies (a policy's death is one of `failures()`, a saga run's one of `deaths()`). The
model's `build` runs once, here; `close()` hands what it made to `release`.

Nothing a command causes runs until `settle()`: the policies, saga steps and due commands that are ready
run in the order they were queued, each JavaScript handler holding its turn as in a story ("Async
handlers" below), and the adapters' calls are awaited, until nothing is left. Policies and sagas act
through the same `Fx` (its clock is the host's, its vault the host's). Values cross as they do for
`runStory`. Each method's `options` may give `services` (`{key: value}`, over the host's, as a command's
middleware would provide them) and `parentSpan` (the span the call is made in; the host's `parentSpan` by
default).

| Method | Answers |
| --- | --- |
| `send(command, { commandId?, services?, parentSpan? })` | `{ok: true, value: reply, stream, version, events, commits}` (as `fx.send`'s), or `{ok: false, error}`: its rejection, or `{_tag: "CommandIdReused", commandId}` for another command under an id an instance accepted (not applied). Sent again under its id it answers its first receipt, with its events as they are now. Without `commandId` the host derives `host:1`, `host:2`, ... |
| `schedule(command, { at \| after, commandId?, services?, parentSpan? })` | `{commandId, at}` (`at`, epoch millis, or `after`, millis on the clock). It fires as the host settles once the clock reaches it. Under a `commandId` the instance has, it replaces that command |
| `unschedule(aggregate, id, commandId, { parentSpan? })` | `{ok: true}`, or `{ok: false, error: {_tag, aggregate, id, commandId}}` with `_tag` `NotScheduled`, `AlreadyCancelled` or `AlreadyExecuted` |
| `state(aggregate, id)`, `version(aggregate, id)`, `events(aggregate, id)` | the state now (`initial` when it recorded nothing); its last event's number (0); `[{seq, event}]`, with gaps a rewrite or a compaction left |
| `view(view, key)` | the key's state now, or `undefined` when no event reached it |
| `entries(stream, key)` | `[{seq, at, event}]`, every entry appended to the key, in order |
| `query(query, input, { after?, take?, services?, parentSpan? })` | `{ok: true, value}` (a paged query's `{entries, cursor}`; `after` and `take` as a `Query` step's page), or `{ok: false, error}` with its refusal of the caller |
| `rewrite(aggregate, id, rewrite, input, { rewriteId?, parentSpan? })` | `{ok: true, value: {stream, aggregate, id, rewriteId, changed}}`, or `{ok: false, error: {_tag: "InvariantBroken", ...}}` (as `fx.rewrite`'s). Every view and projection has followed it when it returns. A run under a `rewriteId` the instance has seen changes nothing and answers the first receipt |
| `rewritten(receipt)` | `{ok: true}` when everything built from the instance reflects the rewrite `receipt` names (it does once `rewrite` returns), or `{ok: false, error}`: `{_tag: "NeverRan", stream, rewriteId}`, or `{_tag: "Untaken", stream, rewriteId, failures}` when a view or projection failed taking it |
| `compact(aggregate, id, compaction, { parentSpan? })` | `{ok: true, value: {stream, version, compacted}}`, or `{ok: false, error: {_tag: "CompactionLossy", ...}}` |
| `start(saga, key, input, { parentSpan? })` | `{saga, key}`; starting a run under a key twice runs it once, with the first input. The run is given none of the services of the host or its caller: `services` is `INVALID` |
| `status(saga, key)` | as `fx.status`'s |
| `result(saga, key)` | a `Promise` of `{ok: true, value}` or `{ok: false, error}` once the run ends, which it does as the host settles: await it beside `settle()` (or after it). It rejects `DEFECT` when the run dies, and `INTERRUPTED` when it was interrupted |
| `signal(saga, key, signal, value)` | `undefined`; the run goes on as the host settles |
| `interrupt(saga, key)` | `undefined`; the run stops where it waits as the host settles (as `fx.interrupt`) |
| `now()`, `nextWake()` | the clock, in epoch millis; when the next scheduled command, saga sleep or wait's timeout falls due (`undefined`: nothing waits on the clock) |
| `setClock(at)`, `advance(ms)` | move the clock (`at` as `start`): `setClock` answers `{ok: true}` or `{ok: false, error: {_tag: "ClockMovedBack", now, at}}`. What falls due runs on the next `settle()` |
| `settle()` | a `Promise` of `undefined` once the model is idle |
| `failures()`, `deaths()`, `commits()` | upstream's `Control`: each failure so far as text (a policy's reaction, a scheduled command or a projection's handler that died); `[{saga, key, defect}]` (`defect` as `fx.status` answers it); `[{stream, seq}]` in commit order |
| `close()` | `undefined`: releases what `build` made. Every later call throws `INVALID` |

An adapter or a handler may call the host while it settles (a `settle()` from inside one rejects
`INVALID`: units never run inside one another). Failures that are
not the model's answer throw (a `Promise` rejects) with a `code`: `INVALID` (a name the model does not
have, an option of the wrong shape, an integer past ±(2^53 − 1) given or to be answered, a host that is closed, `close()` while a `settle()` or a `result()`
it returned is pending); `DEFECT`, upstream's die (nothing in the model decides a command, a rewrite or a
compaction the model does not list for the aggregate, a decision's command scheduled, an event its aggregate does not declare, a query's handler that died, a saga run that
died, a model that did not settle: a policy or saga that loops); `CALLBACK` (a callback threw; `INVALID` when
it answered what it may not): one the runtime called (a command's `keyOf` too) halts the host, and every
later call that runs the model throws it;
`PANIC`. A telemetry function that throws
fails the call that reached it (what the call did stands) and every later call that runs the model or
records telemetry, with its error; reads go on.

