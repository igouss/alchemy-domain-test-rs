Up: [The API](../the-api.md)

### `runStory(model, options, steps)`

`options`: `{ stub?, adapters?, tracer?, meter?, parentSpan? }`. A system in `stub` (`["Approval"]`) has its calls
answered by the story's `Answer` steps; any other runs through its adapter (`adapters: { Approval: { check: async
(args) => ({ ok, value | error }) } }`), and the story asserts each such call with `Call` and then `Returned`.
`tracer`, `meter` and `parentSpan` are in [Telemetry](telemetry.md).

`steps` is an array of step objects, each tagged as upstream's step is:

| Step | Fields |
| --- | --- |
| `Given` | `aggregate, id, events` |
| `When` | `command`, and an optional `commandId` to send it under (else `story:<step>`) |
| `Then` | `aggregate, id, events`: events and `anyOrder`/`inOrder` groups; `[]` for nothing new |
| `Rejected`, `Replied` | `rejection`; `reply` |
| `State` | `aggregate, id`, and one of `expected` (equal), `partial` (upstream's partial match) or `check` (a function of the state, passing when truthy) |
| `View` | `view, key`, and one of `expected`, `partial`, `check`, or `none: true` |
| `Call` | `system, operation, tag?`, and `args` (a partial match), `check`, or neither |
| `Answer` | `system, operation, tag?, exit`: `{ _tag: "Success", value }`, `{ _tag: "Failure", error }` or `{ _tag: "Die", defect }` |
| `Returned` | `system, operation, tag?, expected`: `Success`, `Failure` or `{ _tag: "Died" }` |
| `Clock`, `Advance` | `at` (epoch milliseconds or RFC 3339); `by` (milliseconds) |
| `Provide` | `key`, and `value`, or `make: ({ command, refs }) => ({ ok, value \| error })`, run at each `When` after it |
| `Start`, `Signal`, `Saga` | `saga, key`, and `input`; `signal, value`; `expected` (a status, as `fx.status` answers) |
| `Emitted` | `view, key`, and `events` (each a partial match) or `check` |
| `Streamed` | `stream, key, events`: the entries appended since the last `Streamed` on the key |
| `Query` | `query, input, page` (`{ after, take }`), and one of `rows`, `partial`, `check`, or none: the query refuses, and a `Rejected` step asserts with what |
| `Rewrite`, `Compact` | `aggregate, id`, and `rewrite, input`; `compaction` |
| `Shred` | `subject` |

Upstream's `Probe` and `Loose` steps, and `options.host`, are `NOT_PORTED`.
