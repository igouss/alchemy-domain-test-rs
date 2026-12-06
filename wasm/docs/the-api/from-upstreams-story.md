Up: [wasm/docs/the-api.md](../the-api.md)

### From upstream's `Story` to this API

| Upstream | Here |
| --- | --- |
| `Story.make(Model, { layer, stub })` | `defineModel(...)` once per model, its `build` building the Layer for each run (the implementations its `react`, `project`, `handle` and `run` callbacks are given), then `runStory(model, { stub, adapters }, steps)` per story |
| `Story.given(ref, ...events)` | `{ _tag: "Given", aggregate: ref.aggregate, id: ref.id, events }` |
| `Story.when(command)` | `{ _tag: "When", command }` |
| `Story.then(ref, ...expected)` | `{ _tag: "Then", aggregate, id, events }`; `Story.anyOrder(...)` / `Story.inOrder(...)` → `anyOrder([...])` / `inOrder([...])` |
| `Story.rejected(r)`, `Story.replied(v)` | `{ _tag: "Rejected", rejection }`, `{ _tag: "Replied", reply }` |
| `Story.state(ref, partial)` / `(ref, fn)` | `{ _tag: "State", ..., partial }` / `check: (s) => { try { fn(s); return true } catch { return false } }` |
| `Story.view(view, key, partial \| fn \| Story.none)` | `{ _tag: "View", view, key, partial \| check \| none: true }` |
| `Story.call([tag,] op, args)` | `{ _tag: "Call", tag, system, operation, args \| check }`: plain-JSON `args` as they are, anything else as a `check` running upstream's partial match |
| `Story.succeed / fail / die([tag,] op, x)` | `{ _tag: "Answer", tag, system, operation, exit: { _tag: "Success", value } / { _tag: "Failure", error } / { _tag: "Die", defect } }` |
| `Story.returned / failed([tag,] op, x)`, `Story.died([tag,] op)` | `{ _tag: "Returned", ..., expected: { _tag: "Success", value } / { _tag: "Failure", error } / { _tag: "Died" } }` |
| `Story.emitted(view, key, ...events \| fn)` | `{ _tag: "Emitted", view, key, events \| check }` |
| `Story.clock(at)`, `Story.advance(by)` | `{ _tag: "Clock", at }` (millis or a string), `{ _tag: "Advance", by: millis }` |
| `Story.provide(Tag, value)`, `Story.provideWith(Tag, make)` | `{ _tag: "Provide", key: Tag.key, value }`, `{ _tag: "Provide", key, make }` |
| `Story.start / signal / saga` | `Start` / `Signal` (`signal`: the deferred's name) / `Saga` |
| `Story.streamed(Stream, key, ...events)` | `{ _tag: "Streamed", stream, key, events }` |
| `Story.query(Query, input, expected?, page?)` | `{ _tag: "Query", query, input, page, rows \| partial \| check }` |
| `Story.rewrite(ref, rewrite)` | `{ _tag: "Rewrite", aggregate, id, rewrite: rewrite._tag, input }`; a `quietly` rewrite or compaction is refused by the shim (the story dies `not ported: Story.quietly ...`): the binding's `Rewrite` and `Compact` steps take no `quiet`. Upstream's `quietly` is `@internal`, used only by Verify (`Verify/internal/Histories.ts`, which runs upstream's own Story) |
| `Story.compact(ref, Compaction)` | `{ _tag: "Compact", aggregate, id, compaction }` |
| `Story.shred(subject)` | `{ _tag: "Shred", subject }` |
| `Story.probe`, `loose` | `NOT_PORTED` |

The failure report is the library's, written in the binding's `Upstream` dialect (`wasm/src/dialect.rs`,
the library's `DynStory::dialect`): values as upstream's `show` and `brief`, groups as `anyOrder(..)`/`inOrder(..)`,
the hint `wrap them in Story.anyOrder(...)`, how a real call ended as `{"_tag":"Success","value":..}`, and
upstream's step names. The report's layout (the step list, "events so far") is the library's. A state or view
checked with `check` fails with `<label> does not pass the check\n  actual   <state>`.

