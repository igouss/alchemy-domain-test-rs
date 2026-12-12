Up: [conformance/docs/results/where-the-logic-runs.md](../where-the-logic-runs.md)

### Services and middleware

| logic | runs in | where |
| --- | --- | --- |
| `provide`: the service, by key, for every later send | library (Rust) (`DynScenario::provide`) | src/wasm/steps/environment.rs |
| `provideWith`'s `make`, once per command, with the instances it is for | shim (JS, upstream code), given the command and the instances the library routed (`Sent::targets`; routed from the shim in this run) | shim/story/steps.ts `Provide`; src/wasm/steps/environment.rs `provide` |
| the services `decide` and a query read, as an Effect context | shim (JS, upstream code) | shim/story/session.ts `servicesOf` |
| services a policy provides around a send (`RequestContext.capture`/`restore`) | shim (JS, upstream code) captures; binding (Rust) applies with `Effects::with` | shim/story/session.ts `carried`; src/wasm/task/commands.rs `providing` |
| Api middleware | not ported (a model with Apis is refused) |  |

