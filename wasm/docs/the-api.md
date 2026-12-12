Up: [wasm/README.md](../README.md)

## The API

Everything is exported from `pkg/alchemy_domain_test_wasm.js`.

| Export | What it does |
| --- | --- |
| `defineModel(definition)` | Reads and checks a model; returns a `Model` (its `name` is a getter). Throws an `Error` with a `code` (below). |
| `runStory(model, options, steps)` | Runs a story: a `Promise` of its outcome. Rejects (with a `code`) when the story cannot be run at all. |
| `createHost(model, options)` | Builds a `Host`: the model run outside a story, driven by its caller (see "`createHost`" below). |
| `anyOrder(items)`, `inOrder(items)` | Groups for a `Then` step's `events`: `{"~order": "any" \| "in", items}`. They nest. |
| `Fx` | The class of the object a policy or saga handler is given. Not constructed from JavaScript. |
| `Host` | The class of what `createHost` returns. Not constructed from JavaScript. |
| `Driven` | Internal: a future of the module (a story's run, a host's `settle`, a wait for a saga's result) that `src/wasm/runtime.js`'s `drive` polls. |

### Contents

- [Values](the-api/values.md)
- [`defineModel(definition)`](the-api/define-model.md)
- [`defineModel(definition)`: the callbacks](the-api/define-model-callbacks.md)
- [`Fx`: what policies and sagas act through](the-api/fx.md)
- [`runStory(model, options, steps)`](the-api/run-story.md)
- [Telemetry](the-api/telemetry.md)
- [The outcome](the-api/the-outcome.md)
- [`createHost(model, options)`: a model outside a story](the-api/create-host.md)
- [From upstream's `Story` to this API](the-api/from-upstreams-story.md)
