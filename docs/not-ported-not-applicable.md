Up: [What is not ported](what-is-not-ported.md)

## Not applicable to a Rust test library

What serves a deployed application rather than its tests. A model runs outside a story in memory: see
[Running a model outside a story](running-a-model-outside-a-story.md).

- **Apis, CLIs and MCP tools, and what reaches a model through them**: HTTP, WebSockets, OpenAPI, a client's
  middleware (a query or a command declares the request context its middleware would provide, its `context`,
  and a story or a caller provides it), the wire round trip of the answer (types are the schema), the trace a
  live read carries to the server, and the spans of an Api's reads; their definition checks (`UnroutedCommand`,
  `UnknownRequestContext`, `ToolNameTooLong`, `DuplicateTool`, `ReservedFlag`, `DuplicateFlag`,
  `DuplicateCommand`, `MissingGroup`); and receipts signed with a key (`ReceiptKey`, a secret, a kept key or a
  cloud key service), which a remote client checks: a receipt here is not signed.
- **AI blocks**, and `Story.make`'s `host` (an AI process hosted beside the model).
- **Clients**: client bindings (Effect UI, Foldkit, and the examples' web apps, with their UI stories).
- **Platforms**: hosting on a platform (Durable Objects, Cloudflare, AWS, GCP, Effect Cluster, a deployed
  server), with its definition checks (`DecisionsUnsupported`, `MissingWorkflowEngine`, `ModelHostedTwice`), and what a
  deploy does to a hosted model: a redeploy, a deploy interrupted and started again, the backfill that fills a
  view across Durable Objects (Backfill.ts), views a deploy fills as they are read (`Model.layer`'s `lazy`,
  `LazyViewNeedsOneSource`), `Model.layer`'s `legacyData` (Durable Objects class names), moves, upgrades,
  jurisdictions and location hints; and data a deployed store kept the way it stored it before rewrites
  existed (Rewrite.test.ts's "data stored before them"): a story's or a host's store is built afresh each run,
  so nothing in it was ever stored another way. `Model.layer`'s `telemetry: { views }` is
  `HostBuilder::trace_views`. `TwoPhase` (TwoPhase.ts), the two-phase commit a decision takes across instances
  that each keep their own storage, is used only by the Durable Objects platform (DurableObjects.ts); a story,
  the runtime and a `Host` commit a decision's events in one step, in one memory, as upstream's in-memory
  platform does, and no suite of conformance/suites.mjs names it.
- **Versions**: a view's or a projection's `version` (Kernel.ts `versionOf`, `generationOf`, `NewerGeneration`), which
  rebuilds a view or reruns a projection over history when its deployed store outlives a change to it: a story
  and a `Host` build every store afresh and project all history into it, so no store is ever at another version.
- **Production keys**: the live vault (`VaultLive`, AES-256-GCM, key stores and key wraps): a story always runs on the test
  vault, so `VaultMissing` (a command carries a plain value and the model has no vault) cannot arise. (`Unsealed`
  is ported: see [Sealed values and the vault](sealed-values-and-the-vault.md).)
