Up: [wasm/docs/the-api.md](../the-api.md)

### `runStory(model, options, steps)`

`options`: `{ stub?: ["Approval", ...], adapters?: { Approval: { check: async (args) => ({ ok, value | error }) } }, tracer?, meter?, parentSpan? }`
(`tracer`, `meter`, `parentSpan` and an adapter given as `{ call, observesCalls }`: see "Telemetry").
A stubbed system's calls wait for the story's `Answer` steps; the operations of a system that is not stubbed
run through their adapter, and the story asserts each with `Call`, then `Returned`. An operation with
neither dies when called, as the library says. `options.host` rejects `NOT_PORTED`.

`steps`: an array of step objects, each with upstream's `_tag`:

| Step | Fields |
| --- | --- |
| `Given` | `aggregate, id, events` |
| `When` | `command`, and `commandId` (optional): the id it is sent under, else `story:<step>`. Sent again under it, a command answers its first receipt and runs nothing again; another command under it is rejected `{_tag: "CommandIdReused", commandId}`, which a `Rejected` step asserts. A command nothing in the model decides fails the step (`When: nothing in the model M decides C: ...`) |
| `Then` | `aggregate, id, events`: events and `anyOrder`/`inOrder` groups; `[]`: nothing new |
| `Rejected` | `rejection` |
| `Replied` | `reply` |
| `State` | `aggregate, id`, and one of `expected` (the whole state, equal), `partial` (upstream's partial match: every field it names matches, recursively), `check` (a function of the state: passes when it answers truthy; it fails when it answers falsy or throws) |
| `View` | `view, key`, and one of `expected`, `partial`, `check`, or `none: true` (no event reached the key) |
| `Call` | `system, operation, tag?`, and `args` (a partial match), `check` (a function of the arguments), or neither (any arguments) |
| `Answer` | `system, operation, tag?, exit`: `{_tag: "Success", value}`, `{_tag: "Failure", error}` or `{_tag: "Die", defect}` (the defect is shown as `String(defect)`; a run it kills keeps `defect` itself, as `fx.status` answers it) |
| `Returned` | `system, operation, tag?, expected`: `{_tag: "Success", value}`, `{_tag: "Failure", error}` or `{_tag: "Died"}` (any defect) |
| `Clock` | `at`: epoch milliseconds, or an RFC 3339 string |
| `Advance` | `by`: milliseconds; a negative or non-finite `by` (or not a number) fails the step |
| `Provide` | `key`, and `value`, or `make: ({ command, refs: [{ aggregate, id }] }) => ({ok: true, value} \| {ok: false, error})` (synchronous, run at each `When` after it; `refs`: every instance the command names, in the order a decision's `keyOf` names them) |
| `Start` | `saga, key, input` |
| `Signal` | `saga, key, signal, value` |
| `Saga` | `saga, key, expected`: `{_tag: "NotStarted" \| "Running" \| "Interrupted" \| "Died"}`, `{_tag: "Completed", result}` or `{_tag: "Rejected", rejection}`; `{_tag: "Died"}` matches any defect, and with a `defect` the run's must read as `String(defect)` does |
| `Emitted` | `view, key`, and `events` (what the key emitted, in order, each a partial match) or `check` (a function of `[{ event, state }]`) |
| `Streamed` | `stream, key, events`: the next entries appended to the key since the last `Streamed` on it, compared with equality (upstream's); `events: []`: nothing new |
| `Query` | `query, input, page` (`{ after, take }`, `take` any number: rounded down, `NaN` the default, an infinity the largest or smallest; a query that is not paged reads no page, as upstream's), and one of `rows` (a paged query's rows, each matched partially, and no more), `partial` (a result, matched partially), `check` (a function of the answer, `{ entries, cursor }` for a paged query: a throw fails the step with `String(error)`), or none: the query refuses the caller, and a `Rejected` step next asserts with what |
| `Rewrite` | `aggregate, id, rewrite, input` (`{_tag, ...fields}`): runs it under the id `story:<step>`; a refusal fails the story `Rewrite: <message>`, and so does a rewrite the model does not list for the aggregate (`Rewrite: DefinitionError: the model M does not list the rewrite R of A`; a `Compact` step's likewise). A `Then` after it sees what commits after it, and what was new before it |
| `Compact` | `aggregate, id, compaction`: a refusal fails the story `Compact: <message>`; the roll-up is new to a `Then` |
| `Shred` | `subject`: shreds the subject's key in the story's vault |
| `Probe`, `Loose` | `NOT_PORTED` |

Keys and ids are strings (a number is written as one). Saga keys too: a shim turns upstream's refs into ids.

