Up: [conformance/docs/results/where-the-logic-runs.md](../where-the-logic-runs.md)

### Projection

| logic | runs in | where |
| --- | --- | --- |
| `on`, which `keyOf` function an input goes to, routes, positions | binding (Rust) and library (Rust) | src/wasm/callbacks/projections.rs; src/runtime/deliver/projections.rs |
| the `keyOf` functions, the handler and its `rewrite` handler (`runInstantly`) | shim (JS, upstream code) | shim/story/blocks/consumers.ts `projectionDefs` |
| whether a run's implementation has a `rewrite` handler | shim (JS) reads it from the run's Layer (`followsRewrites(run)`); library (Rust) per run (`ProjectionHandler::rewriter`) | shim/story/blocks/consumers.ts `projectionDefs`; src/wasm/callbacks/projections.rs `rewrite_of` |
| which projections a rewrite reaches (`rewriteReach`: the tags it changes, through views, by each consumer's `on`), and refusing the model when a run builds handlers that do not follow one it reaches (`MissingRewriteHandler`) | library (Rust) | src/dynamic/model/reach.rs; src/runtime/handlers.rs `unfollowed` |
| the tags a rewrite changes (`Object.keys(events)`), a view's tags per source (its `evolve`/`emit` keys and `events`) | shim (JS) passes `changes`; binding (Rust) reads a view's handlers | shim/story/blocks/revisions.ts; src/wasm/def/views.rs `ViewDef::on` |
| an append to a stream it does not list in `writes` | library (Rust) | src/runtime/deliver/projections.rs |
| an append with an origin other than the input being handled (`ForeignAppend`) | shim (JS, upstream code) (the origin is a JS object's identity) | shim/story/host/clients.ts `hostStreams` (`append`) |
| what a rewrite hands each projection (before, after, position) | library (Rust) | src/runtime/rewrite/revise.rs; src/runtime/deliver/projections.rs |

