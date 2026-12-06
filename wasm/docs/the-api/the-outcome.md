Up: [wasm/docs/the-api.md](../the-api.md)

### The outcome

`runStory` resolves with `{ ok: true }`, or with the library's `StoryFailure`:

```js
{
  ok: false,
  failure: {
    step: 2,                     // the failed step, from 1 (the last step for a failure at the end)
    reason: "State: Counter/c-1\n  expected {...}\n  actual   {...}",   // why, without the step list
    message: "<reason>\n\n  ✓ 1 Given ...\n  ✗ 2 State ...\n  events so far\n    Counter/c-1: Incremented",
    steps: [{ step: 1, kind: "Given", status: "passed", summary: "..." }, { step: 2, kind: "State", status: "failed", ... }],
                                 // status: "passed" | "failed" | "not-run"
    events: { "Counter/c-1": ["Incremented"] },   // the tags committed so far, per touched aggregate
    order: [],                   // when it failed only in another order: "<writer> ran before <writer>", ...
  },
}
```

It **rejects** with an `Error` whose `code` says why the story could not be run:

| `code` | Why |
| --- | --- |
| `INVALID` | a step, an option or a definition of the wrong shape, or a name the model does not have. Step errors start with `step <n> (<Tag>): `. An integer (a time, a duration, a count) must be a safe integer, within ±(2^53 − 1), where a JS number holds every integer exactly; one the runtime would hand to JavaScript past that bound (a time past it: the clock, or a deadline) is `INVALID` too, never a rounded number (a policy's reaction or a compaction's `archive` it would be handed to dies with that message instead). |
| `NOT_PORTED` | a feature of `@alchemy.run/domain` the port does not have: the message is `not ported: <feature>` |
| `CALLBACK` | a synchronous callback threw (its error is the `cause`) |
| `PANIC` | the Rust code panicked: the message is the panic's. The module cannot be used again; later calls throw `PANIC` too. |

A wait of a saga run that is interrupted rejects with `code` `INTERRUPTED` (see the saga `run` row); it is
the handler's to catch, and never what `runStory` rejects with.

