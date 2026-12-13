Up: [The API](../the-api.md)

### `Fx`: what policies and sagas act through

Every method returns a promise. The runtime performs the requests a handler made together, in the order made, each
inside the task's own turn ([Async handlers](../how-the-hard-problems-are-solved.md#async-handlers-and-orders-that-javascript-timing-cannot-change)):
`Promise.all` over two `fx.call`s leaves both calls pending for the story to answer, in any order. Each mirrors a
step of upstream's clients, and answers as the library's `Effects` does; each method's doc comment, in the
package's `.d.ts`, says the rest.

| Method | Resolves with |
| --- | --- |
| `fx.send(command, services?, { commandId? })` | `{ ok: true, value: reply, stream, version, events, commits }` or `{ ok: false, error: rejection }`. Under a `commandId` of its own, a command sent again answers its first receipt. `services` reach `decide` over the story's |
| `fx.call(system, operation, args)` | `{ ok: true, value }` or `{ ok: false, error }`; a stubbed call waits for the story's `Answer` step |
| `fx.schedule(command, { at \| after, commandId? }, services?)` | `{ commandId, at }`: sent when the clock reaches `at`; under a `commandId` the instance has, it replaces that command |
| `fx.unschedule(aggregate, id, commandId)` | `{ ok: true }`, or `{ ok: false, error }` (`AlreadyExecuted`, `AlreadyCancelled`, `NotScheduled`) |
| `fx.state(aggregate, id)`, `fx.view(view, key)` | the state now; a view key no event reached is `undefined` |
| `fx.start(saga, key, input)`, `fx.signal(saga, key, signal, value)`, `fx.interrupt(saga, key)` | `undefined` |
| `fx.status(saga, key)` | `{ _tag }` of `NotStarted`, `Running`, `Interrupted`, `Completed` (`result`), `Rejected` (`rejection`) or `Died` (`defect`) |
| `fx.result(saga, key)` | once the run ends: `{ ok: true, value }` or `{ ok: false, error }`; a run that dies ends the waiting task with its defect |
| `fx.interrupted()` | never settles: the task ends interrupted |
| `fx.sleep(ms)`, `fx.wait(signal)`, `fx.waitFor(signal, ms)` | once the story's clock has moved that far; the signal's value; `{ ok: true, value }` or `{ ok: false }` past `ms` |
| `fx.now()` | the clock, in epoch milliseconds |
| `fx.seal(subject, value)`, `fx.settle(value)`, `fx.open(sealed)`, `fx.shred(subject)` | the story's vault: a `{ subject, box }`; the value with what it holds still plain sealed; `{ ok: true, value: { value } }`, `null` once shredded; nothing |
| `fx.rewrite(aggregate, id, rewrite, input, { rewriteId? })` | `{ ok: true, value: { stream, aggregate, id, rewriteId, changed } }` once every view and projection followed it, or `{ ok: false, error }` (`InvariantBroken`) |
| `fx.compact(aggregate, id, compaction)` | `{ ok: true, value: { stream, version, compacted } }`, or `{ ok: false, error }` (`CompactionLossy`) |

`fx.span` is the context of the span the handler runs in, and `fx.within(span)` an `Fx` whose requests are made in
a span the handler opened inside it (see [Telemetry](telemetry.md)).

A request of the wrong shape, or naming what the model does not have, rejects with `INVALID`, for the handler to
catch or let end the task. A command nothing in the model decides, and a rewrite or compaction the model does not
list, are defects: the task dies, as upstream's does.
