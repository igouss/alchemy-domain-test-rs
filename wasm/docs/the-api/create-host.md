Up: [The API](../the-api.md)

### `createHost(model, options)`: a model outside a story

A `Host` is the library's `Host` ([Running a model outside a story](../../../docs/running-a-model-outside-a-story.md))
by name: the model run on the same runtime a story uses, driven by its caller (a server, a REPL, a test that is not
a story). It is upstream's `InMemory` platform with its `Control`, but for the real-clock mode: the clock moves only
when the caller moves it.

`options`: `{ adapters?, tracer?, meter?, parentSpan?, telemetry?: { views? }, services?, start? }`, as `runStory`'s,
with `services` given to every call, `start` the clock's first time (2026-01-01 without it), and
`telemetry.views: false` leaving out each view's fold span, as upstream's hosted model can. A host has no stubs:
an operation without an adapter dies when called. The model's `build` runs once, here, and `close()` releases it.

Nothing a command causes runs until `settle()`: the policies, saga steps and due commands that are ready run in
the order they were queued, each JavaScript handler holding its turn as in a story, and adapters are awaited, until
nothing is left. Each method's doc comment, which the package's `.d.ts` carries, says what it answers; a method
may take `services` and `parentSpan` for that call. They are:

- Commands: `send`, `schedule`, `unschedule`.
- Reads: `state`, `version`, `events`, `view`, `entries`, `query`.
- Revisions: `rewrite`, `rewritten(receipt)` (whether everything built from the instance reflects it), `compact`.
- Sagas: `start` (`{ saga, key }`), `status`, `result` (a promise that ends as the host settles, and rejects
  `DEFECT` or `INTERRUPTED` where a task would die or be interrupted), `signal`, `interrupt`.
- The clock: `now`, `nextWake`, `setClock`, `advance`; what falls due runs on the next `settle()`.
- Upstream's `Control`: `failures()`, `deaths()`, `commits()`.

What is not the model's answer throws (a promise rejects) with a `code`: `INVALID`, `DEFECT` (upstream's die: a
command nothing decides, a query's handler or a saga run that died, a model that does not settle), `CALLBACK` (a
callback the runtime called threw: it halts the host) or `PANIC`. A `settle()` from inside a handler rejects:
units never run inside one another.
