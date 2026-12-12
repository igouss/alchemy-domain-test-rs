Up: [README.md](../README.md)

## What is not ported

- **Most of the prover.** An aggregate's invariants and transitions are proved (see [Proving an aggregate's
  rules](proving-rules.md)). The following are not proved:
  - a model's invariants and relations, rewrites and compactions (upstream proves a rewrite breaks no rule of
    its aggregate)
  - decisions: upstream's `Prove.decision` proves that a decision keeps the rules of every aggregate it reads,
    and its own.
    That prover is not ported; it is a missing feature, not a shortcut taken in what is ported. A decision's
    command is checked by the search like any other, its own `transitions` are checked on every step that
    records (`Unproved::Decision`), and an aggregate a decision reads keeps its rules unproved
    (`Gap::Decision`). [`prove/README.md`](../prove/README.md) says what porting it takes.
  - time moved by a span a command or a state holds, and the span between two times (`DateTime.distance`): a
    `Timestamp` moves by a concrete `Duration` only
  - a model's own rules in a lock, kept by name where upstream keeps each one's source (a Rust rule is a closure)
  - suggested invariants
  - the schema fit and the conformance of what the explorer read

  Those rules are checked.
- **Blocks**: Apis, CLIs and MCP tools, and what reaches a model through them (HTTP, WebSockets, OpenAPI, a
  client's middleware); AI blocks; client bindings (Effect UI, Foldkit, and the examples' web apps, with their UI
  stories); and hosting on a platform (Durable Objects, Cloudflare, AWS, GCP, Effect Cluster, a deployed server),
  with what a deploy does to a hosted model (a view or projection added after its history is caught up on it,
  backfilled, rebuilt at a new version or filled lazily; moves, upgrades, jurisdictions and location hints) and
  upstream's in-memory platform's `drain`. A model runs outside a story in memory: see "Running a model outside a
  story".
- Of declarations: annotations (`Domain.Annotations`: a declaration's description, a rejection's `httpApiStatus`,
  the keys an app adds), and reading a model's declarations back as values (`Model.commands`, a decision's
  `reads`): a Rust declaration's documentation is its doc comment, and its parts are its types.
- Of aggregates and views: `Aggregate.predict` and `View.evolve`, a client's prediction of a command and of what
  a view folds from it: a typed `decide` and `evolve` are functions a client calls itself, with a `Cx` it makes,
  which carries the command id, the version and the time, and no stream (the command's target names its instance).
- Of hosting: calls from several threads (a host is single-threaded, as the runtime is), so upstream's senders
  racing on one instance cannot arise.
- Of external systems: the schema checks of a call (`ExternalSystemSchemaError`, undeclared fields dropped,
  `validate: false`): a typed operation's input, output and error are Rust types, so an adapter cannot answer what
  its operation does not declare.
- Of receipts: receipts signed with a key (`ReceiptKey`, a secret, a kept key or a cloud key service); a receipt
  here is not signed.
- Of the vault: the live vault (`VaultLive`, AES-256-GCM, key stores and key wraps), since a story always runs
  on the test vault. `VaultMissing` (a command carries a plain value and the model has no vault) cannot arise:
  a story always has its vault. (`Unsealed` is ported: see "Sealed values and the vault".)
- Of rewrites: a story's rewrite step does not call `rewritten`: a failure taking the rewrite fails the step first. <!-- test: tests/platform/host/rewrites.rs::a_storys_rewrite_step_fails_when_a_projection_fails_taking_the_rewrite -->
  And a consumer behind the history a rewrite or a compaction changes (Rewrite.test.ts's "a consumer behind" and
  "a key still reading its history", on upstream's manual `InMemory`, which outlives the models deployed on it): a
  view folds each event as it commits, and a story's or a host's store is its own, never handed to another model,
  so no view key is ever behind its instances when a rewrite or a compaction runs. And data a deployed store kept
  the way it stored it before rewrites existed (Rewrite.test.ts's "data stored before them"): a story's or a host's
  store is built afresh each run, so nothing in it was ever stored another way.
- Of upstream's definition checks (DefinitionError.ts), those with nothing to check here: of schemas and JSON
  forms (`InvalidInitial`, `InitialNotJson`, `NoJsonForm`, `PagedWithoutSuccess`, `MissingInitial`: a state, a
  row or an event is a Rust type or a JSON value, never a Schema; a view without `initial` keeps no state), of key
  schemas (`MissingKeyOf`, `WriterKeyMismatch`: keys are strings), of decoding by tag (`DuplicateEventTag`,
  `UnknownEvent`: nothing is decoded by its tag, a value carries its type), of names a JavaScript class reserves
  (`ReservedMember`, `ReservedOperation`), and of what is not ported (Apis, CLIs and MCP tools: `UnroutedCommand`,
  `UnknownRequestContext`, `ToolNameTooLong`, `DuplicateTool`, `ReservedFlag`,
  `DuplicateFlag`, `DuplicateCommand`, `MissingGroup`; platforms and workflow engines: `DecisionsUnsupported`,
  `MissingWorkflowEngine`, `ModelHostedTwice`; versions: `NewerGeneration`; lazy views:
  `LazyViewNeedsOneSource`). The others are ported, at build where upstream checks at build (`DuplicateName`,
  `DuplicateDefinition`, `UnknownSource`, `ConsumesItself`, `NoEmitter`, `UnknownStream`, `TwoWriters`,
  `ImplementedTwice`, `UnknownRead`, `UnknownAggregate`, `UnknownWait`, `NotInModel`, `UnvalidatedRead` (of a
  model defined at run time: a typed guarded view without its validator does not compile); `MissingRewriteHandler`
  as a run builds its handlers) and as a defect where upstream dies (`UndeclaredDecision`, `UnreadRecord`,
  `UndeclaredEvent`, `UndeclaredEmit`, `UnlistedRewrite`, `InvalidRewrite`, `ForeignAppend`). <!-- test: tests/stories/failures/definitions.rs::a_declaration_lists_every_problem --> Two are about a
  JavaScript definition's shape, and the binding has them: `UnmatchedRoute` as `defineModel` reads the view (a
  typed view's routes are values its `key_of` answers, not handler maps), and `UnhandledCommand` when the command
  is sent (a typed aggregate decides each command it lists by its `Decides` impl): the command dies with it, as
  upstream's does (Kernel.ts), through `Exit::Die` from a `CommandSpec`'s `decide`.
- Of stories: the steps `Probe` and `Loose`, internal to upstream's `Verify` (Verify/internal/Histories.ts replays
  a found history with them: `Probe` reads the model mid-story, `Loose` lets a later command be rejected with no
  step saying so); the port's `Verify` checks its runs itself and replays nothing through a story. `Story.make`'s
  `host` (an AI process hosted beside the model): AI blocks are not ported.
- Of rules: a model's rule over what a projection was given (upstream's `bank.Ledger`, the bank's
  `LedgerIsGivenEveryDeposit`): a `World` holds instances and their events, views, what they emitted and
  streams, not a projection's inputs.
- Of a model's relations (`Domain.Relation`), their proof (Relations.ts, `Verify.model`). A relation is
  ported as a rule `Verify` checks, as upstream's search does (ModelSearch.ts `everywhere` checks it over every
  choice of distinct instances), and stands `Checked` at best (`Unproved::Relation`). <!-- test: tests/verification/upstream/relation/mod.rs::a_relation_is_checked_and_asking_for_it_to_be_proved_fails --> Of the options a model is hosted with
  (`Model.layer`): `legacyData` (Durable Objects class names) and `lazy` (views a deploy fills as they are read)
  are about platforms and deploys; `telemetry: { views }` is `HostBuilder::trace_views`.
- Of decisions: `TwoPhase` (TwoPhase.ts), the two-phase commit a decision takes across instances that each keep
  their own storage. Upstream uses it only in its Durable Objects platform (DurableObjects.ts), which is not
  ported; a story, the runtime and a `Host` commit a decision's events in one step, in one memory, as upstream's
  in-memory platform does. No suite of conformance/suites.mjs (story or verify, 34 files) names it, nor does any
  file beside them.
- Of queries: `atLeast` (a story's reads are always caught up; `waitsFor` is declared and checked, and waits for
  nothing), middleware (a query declares the request context its middleware would provide, its `context`, and a
  story provides it), and the wire round trip of the answer (types are
  the schema).
- Of request contexts: the compile error of a step sent without the context its command, query or read declares
  (test/types/Story.ts: `@ts-expect-error Reset needs Story.provide(Test/Operator) before it`). The port refuses
  it as the step runs: `Reset needs the request context Operator, and was sent without it` (asked, read). <!-- test: tests/stories/story/services.rs::a_command_sent_without_its_context_dies_naming_it --> Typing it
  takes a type-level list of what a story has provided, and stable Rust cannot tell two types apart in a trait: a
  story that provides one type twice (the bank's customer, then its agent, both `CurrentActor`) leaves the list
  holding it twice, where finding it is ambiguous (E0283), and replacing it as it is provided again takes the same
  inequality. A step group that provides (`fn deposits() -> Story<WhiteBox, After<DepositMoney>>`) would also
  name the list in its type. A host's `Caller` is in the same place: it provides a type over the host's own.
- Of projections: upstream's `Options` (Projection.ts), which change how one runs, never what it means.
  `version` reruns a projection over history when its deployed store outlives a change to it (Kernel.ts
  `versionOf`, `generationOf`); a story and a `Host` build every store afresh and project all history into it, so
  no store is ever at another version. `batch` hands the handler up to `size` inputs of one key at once. In
  upstream's story (manual `InMemory`, InMemory.ts `process`) `wait` never applies: a probe with `size: 100`
  saw a `given` of three events reach the handler as one batch of 3, and each event a `when` commits as a batch
  of 1, two events of one command included (sizes `[3, 1, 1, 1]`). The runtime hands every input over as its
  event commits, so a story differs only in the `given`, which it hands over one input at a time. <!-- test: tests/platform/telemetry/projections.rs::a_projection_batch_links_to_the_commits_it_handles --> Porting it
  takes a handler over a batch, which may mix sources, where the typed API has one `Projects<S>` impl per
  source. For a handler that takes a batch's inputs in turn it changes only how often the handler runs and its
  telemetry (`domain.batch`, `domain.correlation_ids`): the conformance shim hands a Layer with `batch` (the
  cloudflare example's `Ledger`, `size: 100`, which writes a batch in one round-trip) one input at a time, and
  its stories pass. And `caughtUp`.
- Of sagas: a step that runs again (`Activity.retry`). A typed run is one `async fn` and no step of it runs again,
  so nothing replays the commands a step sent or the commands it scheduled under the ids they had, as
  upstream's workflow engines (its own in memory and Effect Cluster's) replay a retried step.
- Of views: a client's live reads, `watch` (a key's state as it changes), `events` and `list` (the events it
  emitted, as a feed or a page), and `snapshot` (a key's state with the cursor it is valid at and the fact it
  reflects): a client reads a key's state now (`Host::view_as`, a story's `read`), judged by
  the view's validator in the mode `get` alone, and a story checks what a key emitted (`emitted`), unjudged. A
  read's `where` filter.
- Of streams: a client's `watch` and `events` (a key's entries as they are appended), and a page of `list` (a
  client lists every entry, `Host::entries_as`, judged in the mode `list`); and a key type a writer must share
  (keys are strings here).
- Of telemetry: the spans of what is not ported (an Api's reads, and the trace a live read carries to the server,
  `Domain.rewritten`); batches of several inputs (each projection input is a batch of one, so
  `domain.correlation_id` is always set and `domain.batch` is 1); a span per replay of a saga run (a run is one
  span here, across its waits, where upstream's workflow replays it); the folds of a rewrite's rebuild of the
  views. A run that died counts `defect` in `domain.runs`,
  where upstream's reads only a failure's tag and counts `ok`; a policy's or saga's run interrupted when the story
  ends is not counted. <!-- test: tests/platform/telemetry/defects.rs::a_run_that_dies_ends_as_a_defect_and_counts_it --> <!-- test: tests/platform/telemetry/sagas.rs::a_run_still_waiting_when_the_story_ends_ends_interrupted --> <!-- test: tests/platform/telemetry/defects.rs::a_policy_run_left_on_an_unanswered_call_when_the_story_ends_is_not_counted --> No exporter: a `Tracer` and a `Meter` are where an OpenTelemetry SDK plugs in.

### Out of scope

Besides what is above, these of upstream's `Verify` and explorer are left out, each for its reason:

- **Command values a solver picks** (Explore.ts): upstream's explorer reads the TypeScript of `decide` and
  `evolve` and asks a solver for the command values that take a sequence down each path. Here the search sends
  the values `Verify::commands` lists, and every value is the prover's: a proof decides each command over every
  input, and a command it breaks a rule with joins the search. <!-- test: prove/tests/verify/account.rs::a_rule_is_broken_by_the_command_its_proof_found --> Picking values by path takes a reader of Rust's
  `decide`, a second prover beside `alchemy-domain-prove`. Nor does the search pick what an external system answers
  a policy: it tries each answer `Verify::answers` lists, where upstream's solver picks one.
- **Upstream's reader of TypeScript source** (the prover's interpreter of `decide`, `evolve` and rules, its
  models of the library functions it reads, the files it loads, and the conformance tables, page and skill that
  quote it): the port's prover reads Rust (`alchemy-domain-prove`), and its search runs the code.
- **Declarations given as thunks** (a model or a block whose props are functions, for modules that import each
  other): a Rust model is built once, from values.
- **`allow.skipped`**: upstream's explorer leaves out a policy it cannot follow until it is allowed by name; the
  port's search runs every policy, so none is left out.
- **Disagreements between the explorer and the code** ("a model that does not do what the explorer read is not
  verified"): upstream checks its TypeScript reader against the code it read. The port's search runs the code,
  and what the prover does not follow is `NotTranslated` at the line. <!-- test: prove/tests/rules/not_followed.rs::what_cannot_be_followed_is_reported -->

### Planned

What upstream has, checked at its HEAD, that would make a DDD test better and is not ported yet, ranked by
gain per risk. Each is a feature to build, not a shortcut in what is ported. The prover's are in
[prove/docs/short-of-upstreams-prover.md](../prove/docs/short-of-upstreams-prover.md).

1. **Coverage in `Verify`'s report** (upstream's `outcomes`, `reached`, `endings`, `failures`, `idle`,
   `unstarted` and `dead`; Explore.ts, Explore/internal/ModelSearch.ts): each event or rejection a command can
   produce, each saga ending and each state variant, with the shortest sequence that reaches it, or "not
   reached"; the commands no sequence gets accepted; the sequence that reaches a `sometimes`, and the summary of
   the walks (their seed, count and longest). Design: count them as the search runs, and list them in
   `Report`. M.
2. **Fault injection** in `Verify` (upstream's `faults: { redeliver, reorder, rerun }`, each on by default;
   Explore.ts, Faults.test.ts), which checks that policies and sagas are idempotent. `reorder`: the exhaustive
   search tries one other order of two units that conflict (a story already tries every order); S-M.
   `redeliver`: a policy's delivery that called an external system or had a command refused is queued once more,
   its commands under the same ids, and the calls it repeats are reported; M. `rerun`: one saga step runs again,
   as if the run stopped before its result was kept; M.
3. **Counterexamples as runnable code** (Explore/internal/Script.ts): a printed story pastes into a `#[story]`
   and runs, but its values are their `Debug` text, so an enum's variants need to be in scope and a value that is
   a whole argument (an `Int` event) is written as its type (see "Stories"). Design: print values as Rust that
   compiles, through a derive beside `Message`. M.
4. **Rewrites and compactions inside `Verify`'s sequences** (upstream's `histories` and `allow.lossy`, Verify.ts,
   Verify/internal/Histories.ts, Histories.test.ts): each rewrite and compaction applied at each point of each
   sequence, checking that the invariants still hold and that views rebuilt after a compaction read as the
   events do. Design: `Verify::rewrites([..])` given as `commands` are, `histories(n)` and `allow_lossy([..])`,
   each change `Checked` at best. L.
5. **`allow.truncated`**: a search whose budget runs out fails here (`the budget of N sequences ran out`);
   upstream lets it pass when allowed. <!-- test: src/verify/tests/driver.rs::a_budget_that_runs_out_leaves_the_search_undone --> Design: `Verify::allow_truncated()`. S.
