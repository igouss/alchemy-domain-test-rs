Up: [wasm/docs/the-api.md](../the-api.md)

### `Fx`: what policies and sagas act through

Every method returns a promise. The runtime performs the requests together, in the order they were
made, each inside the task's own turn (see "Async handlers" below): `Promise.all` over two `fx.call`s
leaves both calls pending for the story to answer, in any order.

| Method | Resolves with |
| --- | --- |
| `fx.send(command, services?, options?)` | `{ok: true, value: reply, stream: "Counter/c-1", version, events, commits: [{stream, version}]}` (`events`: what it committed, in the order recorded) or `{ok: false, error: rejection}`. `options.commandId`: an id of the handler's own to send it under (upstream's `send(command, { commandId })`): sent again under it, the command answers its first receipt; another command under it fails `{_tag: "CommandIdReused", commandId}`; without it, the id is derived. `commits` has each stream the command was decided on (a decision's: every instance it read, in the order they commit); `stream` and `version` are the first's, as upstream's. `services` (`{key: value}`): what the caller provided around the send (upstream's request context); they reach the command's `decide` over the story's provided ones |
| `fx.call(system, operation, args)` | `{ok: true, value}` or `{ok: false, error}`. A stubbed call waits for the story's `Answer` step; one answered `Die` ends the task with that defect (the promise never settles). |
| `fx.schedule(command, { at: millis } \| { after: millis }, plus an optional commandId, services?)` | `{commandId, at}`. The command is sent when the clock reaches `at`. Scheduling under a `commandId` the instance already has replaces that command, pending or already run; without one the command gets an id derived as a send's, and replaces nothing. A decision's command cannot be scheduled: the task dies `<decision> cannot be scheduled`, as upstream's decision client does. |
| `fx.state(aggregate, id)` | the instance's state now |
| `fx.view(view, key)` | the key's state now, or `undefined` when no event reached it |
| `fx.unschedule(aggregate, id, commandId)` | `{ok: true}`, or `{ok: false, error: {_tag, aggregate, id, commandId}}` with `_tag` `AlreadyExecuted` (it ran first), `AlreadyCancelled` or `NotScheduled` |
| `fx.start(saga, key, input)` | `undefined`; nothing when a run with this key was started already. The run is given none of the services this handler sends with |
| `fx.signal(saga, key, signal, value)` | `undefined`: completes the signal for that run, which gets it when it waits (or at once if it does) |
| `fx.status(saga, key)` | where the run is: `{_tag: "NotStarted" \| "Running" \| "Interrupted"}`, `{_tag: "Completed", result}`, `{_tag: "Rejected", rejection}` or `{_tag: "Died", defect}`, `defect` the value the run threw (or rejected with, or its adapter's call died with), itself, or the runtime's text for a defect of its own |
| `fx.result(saga, key)` | once the run ends (a run not started yet is waited for too): `{ok: true, value}` or `{ok: false, error}`. A run that dies ends the waiting task with the run's own defect, as upstream's `Run.result` does; one interrupted rejects with `INTERRUPTED` (upstream's `Run.result` is interrupted). |
| `fx.interrupt(saga, key)` | `undefined`: the run stops where it waits (upstream's `run.interrupt`); a run not started, or ended, is left as it is |
| `fx.interrupted()` | never settles: the task ends interrupted (upstream's `Effect.interrupt`). A saga run ends `{_tag: "Interrupted"}`, which is no death (a story need not assert it); a policy's reaction fails the story with `a policy or projection failed: policy P ← E (S#n) was interrupted` |
| `fx.sleep(ms)` | `undefined`, once that much time has passed on the story's clock |
| `fx.wait(signal)` | in a saga: the signal's value, however long it takes |
| `fx.waitFor(signal, ms)` | in a saga: `{ok: true, value}`, or `{ok: false}` once `ms` has passed |
| `fx.now()` | the clock, in epoch milliseconds |
| `fx.shred(subject)` | nothing. Shreds the subject's key in the story's vault: nothing sealed for them opens afterwards |
| `fx.open(sealed)` | `{ok: true, value: {value}}` with what a sealed value (`{subject, box}`) holds, `{ok: true, value: null}` once its subject is shredded, or `{ok: false, error: {_tag: "VaultError", subject, reason}}` for a box the story's vault did not seal |
| `fx.seal(subject, value)` | `{subject, box}`: the value sealed as the story's vault seals what a command carries |
| `fx.settle(value)` | `value` with each sealed value in it still plain (`{subject, box: "plain.<json>"}`) sealed, as the runtime seals what a command carries as it arrives (upstream's internal `vault.settle`); one already sealed stays as it is |
| `fx.rewrite(aggregate, id, rewrite, input, { rewriteId? })` | `{ok: true, value: {stream, aggregate, id, rewriteId, changed}}`, or `{ok: false, error: {_tag: "InvariantBroken", aggregate, id, rewrite, invariant}}`. Every view and projection has followed the rewrite when it resolves. `rewriteId` (upstream's `Rewrite.Options`) names the run on its instance: a run under an id the instance has seen changes nothing and answers the first receipt. Without one the run's id is derived from the task, so a saga step run again rewrites once |
| `fx.compact(aggregate, id, compaction)` | `{ok: true, value: {stream, version, compacted}}`, or `{ok: false, error: {_tag: "CompactionLossy", aggregate, id, compaction}}` |

Two members are not requests: `fx.span`, the context of the span the reaction or the run runs in
(`undefined` without a tracer), and `fx.within(span)`, an `Fx` whose requests are made inside a span the
handler opened in that one (its context, minted by the story's tracer): what they send, schedule, call,
rewrite or compact is that span's child, and a saga run they start links to it (the library's
`Effects::in_span`). See "Telemetry".

A request of the wrong shape or naming what the model does not have (an unknown aggregate, a command without
a string `_tag`) rejects its promise with `code: "INVALID"`; the handler may catch it, or let it end the
task as a defect. A command nothing in the model decides, and a rewrite or a compaction the model does not
list for the instance's aggregate, are the runtime's defect: the task dies (`nothing in the model M decides
C: ...`, upstream's `DefinitionError`). A `keyOf` that throws halts the run, as any callback the runtime
calls does.

