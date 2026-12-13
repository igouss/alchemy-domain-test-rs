Up: [wasm/README.md](../README.md)

## The API

Everything is exported from `pkg/alchemy_domain_test_wasm.js`: `defineModel(definition)` reads and checks a
model, `runStory(model, options, steps)` runs a story, `createHost(model, options)` runs a model outside a story,
and `anyOrder(items)` and `inOrder(items)` group a `Then` step's events. `Fx` and `Host` are the classes of what
a handler is given and `createHost` returns; neither is constructed from JavaScript.

- [`defineModel(definition)`](the-api/define-model.md), and [its callbacks](the-api/define-model-callbacks.md)
- [`Fx`: what policies and sagas act through](the-api/fx.md)
- [`runStory(model, options, steps)`](the-api/run-story.md)
- [`createHost(model, options)`](the-api/create-host.md)
- [Telemetry](the-api/telemetry.md)

### Values

Every value that crosses into the runtime is JSON data, kept as its JSON text, so a callback always gets a fresh
copy: mutating it changes nothing the runtime keeps, class instances arrive as plain objects and `Date`s as
strings. A shim that needs decoded values encodes what it hands over and decodes what it gets, as upstream's
runtime encodes events and states. `undefined` stays `undefined`; a value `JSON.stringify` refuses fails where it
is handed over.

Equality is equality of the JSON text, as upstream's `show(a) === show(b)` on encoded values, so it sees key order:
encode both sides the same way. A report shows a value as upstream does, its JSON on a failure's lines and
upstream's `brief` in the step list, and a part written `{"~redacted": value}` compares by its value and shows as
`<redacted>`. A value's tag is its `_tag`: a command is an object whose `_tag` names it, decided by the aggregate
whose `commands` lists that name, on its instance `keyOf(command)`. Keys and ids are strings.

### The outcome

`runStory` resolves with `{ ok: true }`, or with the library's `StoryFailure`, whose report is written in the
binding's `Upstream` dialect: values as upstream's `show` and `brief`, groups as `anyOrder(..)`, upstream's step
names. The layout is the library's.

```js
{
  ok: false,
  failure: {
    step: 2,                     // the failed step, from 1 (the last step for a failure at the end)
    reason: "State: Counter/c-1\n  expected {...}\n  actual   {...}",   // why, without the step list
    message: "<reason>\n\n  ✓ 1 Given ...\n  ✗ 2 State ...\n  events so far\n    Counter/c-1: Incremented",
    steps: [{ step: 1, kind: "Given", status: "passed", summary: "..." }, ...],   // "passed" | "failed" | "not-run"
    events: { "Counter/c-1": ["Incremented"] },   // the tags committed so far, per touched aggregate
    order: [],                   // when it failed only in another order: "<writer> ran before <writer>", ...
  },
}
```

What cannot run at all throws, or rejects, with an `Error` whose `code` says why: `INVALID` (a definition, step
or option of the wrong shape, a name the model does not have, or an integer past ±(2^53 − 1), which is never
rounded), `NOT_PORTED` (a feature of upstream the port does not have: `not ported: <feature>`), `CALLBACK` (a
synchronous callback threw; its error is the `cause`) or `PANIC` (the Rust code panicked; the module cannot be used
again). A host also throws `DEFECT`, and a saga's waits reject `INTERRUPTED`, each the handler's to catch.
