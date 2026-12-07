Up: [README.md](../README.md)

## What is not ported

- **Most of the prover.** An aggregate's invariants and transitions are proved (see "Proving an aggregate's
  rules"). The following are not proved:
  - a model's invariants and relations, rewrites and compactions (upstream proves a rewrite breaks no rule of
    its aggregate)
  - decisions: upstream's `Prove.decision` proves that a decision keeps the rules of every aggregate it reads,
    and its own.
    That prover is not ported; it is a missing feature, not a shortcut taken in what is ported. A decision's
    command is checked by the search like any other, its own `transitions` are checked on every step that
    records (`Unproved::Decision`), and an aggregate a decision reads keeps its rules unproved
    (`Gap::Decision`). [`prove/README.md`](../prove/README.md) says what porting it takes.
  - suggested invariants
  - the schema fit and the conformance of what the explorer read

  Those rules are checked.
- **Blocks**: Apis, and hosting on a platform (Durable Objects, a deployed server). A model runs outside a story
  in memory: see "Running a model outside a story".
- Of the vault: the live vault (`VaultLive`, AES-256-GCM, key stores and key wraps), since a story always runs
  on the test vault. `VaultMissing` (a command carries a plain value and the model has no vault) cannot arise:
  a story always has its vault. (`Unsealed` is ported: see "Sealed values and the vault".)
- Of rewrites: a story's rewrite step does not call `rewritten`: a failure taking the rewrite fails the step first.
  And a consumer behind the history a rewrite or a compaction changes (Rewrite.test.ts's "a consumer behind" and
  "a key still reading its history", on upstream's manual `InMemory`, which outlives the models deployed on it): a
  view folds each event as it commits, and a story's or a host's store is its own, never handed to another model,
  so no view key is ever behind its instances when a rewrite or a compaction runs.
- Of upstream's definition checks (DefinitionError.ts), those with nothing to check here: of schemas and JSON
  forms (`InvalidInitial`, `InitialNotJson`, `NoJsonForm`, `PagedWithoutSuccess`, `MissingInitial`: a state, a
  row or an event is a Rust type or a JSON value, never a Schema; a view without `initial` keeps no state), of key
  schemas (`MissingKeyOf`, `WriterKeyMismatch`: keys are strings), of decoding by tag (`DuplicateEventTag`,
  `UnknownEvent`: nothing is decoded by its tag, a value carries its type), of names a JavaScript class reserves
  (`ReservedMember`, `ReservedOperation`), and of what is not ported (Apis, CLIs and MCP tools: `UnroutedCommand`,
  `UnknownRequestContext`, `UnvalidatedRead`, `ToolNameTooLong`, `DuplicateTool`, `ReservedFlag`,
  `DuplicateFlag`, `DuplicateCommand`, `MissingGroup`; platforms and workflow engines: `DecisionsUnsupported`,
  `MissingWorkflowEngine`, `ModelHostedTwice`; versions: `NewerGeneration`; lazy views:
  `LazyViewNeedsOneSource`). The others are ported, at build where upstream checks at build (`DuplicateName`,
  `DuplicateDefinition`, `UnknownSource`, `ConsumesItself`, `NoEmitter`, `UnknownStream`, `TwoWriters`,
  `ImplementedTwice`, `UnknownRead`, `UnknownAggregate`, `UnknownWait`, `NotInModel`; `MissingRewriteHandler`
  as a run builds its handlers) and as a defect where upstream dies (`UndeclaredDecision`, `UnreadRecord`,
  `UndeclaredEvent`, `UndeclaredEmit`, `UnlistedRewrite`, `InvalidRewrite`, `ForeignAppend`). Two are about a
  JavaScript definition's shape, and the binding has them: `UnmatchedRoute` as `defineModel` reads the view (a
  typed view's routes are values its `key_of` answers, not handler maps), and `UnhandledCommand` when the command
  is sent (a typed aggregate decides each command it lists by its `Decides` impl): the command dies with it, as
  upstream's does (Kernel.ts), through `Exit::Die` from a `CommandSpec`'s `decide`.
- Of stories: the steps `Probe` and `Loose`, internal to upstream's `Verify` (Verify/internal/Histories.ts replays
  a found history with them: `Probe` reads the model mid-story, `Loose` lets a later command be rejected with no
  step saying so); the port's `Verify` checks its runs itself and replays nothing through a story. `Story.make`'s
  `host` (an AI process hosted beside the model): AI blocks are not ported.
- Of rules: a transition that reads the step's command or request context (upstream's `({ before, command,
  after })`, and one that reads `CurrentActor`): a `Transition` is `fn(&S, &S) -> bool`, so the bank's
  `MoneyLeavesOnlyByWithdrawalOrTransfer`, `OnlyAnAgentChangesTheOwner` and
  `ContactDetails.AnAddressIsSealedForItsCustomer` are not ported ([prove/docs/upstreams-verify-tests-classified.md](../prove/docs/upstreams-verify-tests-classified.md)
  says what porting it takes). And a model's rule over what a projection was given (upstream's `bank.Ledger`,
  the bank's `LedgerIsGivenEveryDeposit`): a `World` holds instances and their events, views, what they emitted
  and streams, not a projection's inputs.
- Of a model's relations (`Domain.Relation`), their proof (Relations.ts, `Verify.model`). A relation is
  ported as a rule `Verify` checks, as upstream's search does (ModelSearch.ts `everywhere` checks it over every
  choice of distinct instances), and stands `Checked` at best (`Unproved::Relation`). Of the options a model is hosted with
  (`Model.layer`): `legacyData` (Durable Objects class names) and `lazy` (views a deploy fills as they are read)
  are about platforms and deploys; `telemetry: { views }` is `HostBuilder::trace_views`.
- Of decisions: `TwoPhase` (TwoPhase.ts), the two-phase commit a decision takes across instances that each keep
  their own storage. Upstream uses it only in its Durable Objects platform (DurableObjects.ts), which is not
  ported; a story, the runtime and a `Host` commit a decision's events in one step, in one memory, as upstream's
  in-memory platform does. No suite of conformance/suites.mjs (story or verify, 34 files) names it, nor does any
  file beside them.
- Of queries: `atLeast` (a story's reads are always caught up; `waitsFor` is declared and checked, and waits for
  nothing), middleware (a story provides who asks as a service), and the wire round trip of the answer (types are
  the schema).
- Of projections: upstream's `Options` (Projection.ts), which change how one runs, never what it means.
  `version` reruns a projection over history when its deployed store outlives a change to it (Kernel.ts
  `versionOf`, `generationOf`); a story and a `Host` build every store afresh and project all history into it, so
  no store is ever at another version. `batch` hands the handler up to `size` inputs of one key at once. In
  upstream's story (manual `InMemory`, InMemory.ts `process`) `wait` never applies: a probe with `size: 100`
  saw a `given` of three events reach the handler as one batch of 3, and each event a `when` commits as a batch
  of 1, two events of one command included (sizes `[3, 1, 1, 1]`). The runtime hands every input over as its
  event commits, so a story differs only in the `given`, which it hands over one input at a time. Porting it
  takes a handler over a batch, which may mix sources, where the typed API has one `Projects<S>` impl per
  source. For a handler that takes a batch's inputs in turn it changes only how often the handler runs and its
  telemetry (`domain.batch`, `domain.correlation_ids`): the conformance shim hands a Layer with `batch` (the
  cloudflare example's `Ledger`, `size: 100`, which writes a batch in one round-trip) one input at a time, and
  its stories pass. And `caughtUp`.
- Of sagas: a step that runs again (`Activity.retry`). A typed run is one `async fn` and no step of it runs again,
  so nothing replays the commands a step sent or the commands it scheduled under the ids they had, as
  upstream's workflow engines (its own in memory and Effect Cluster's) replay a retried step.
- Of views: a client's live reads, `watch` (a key's state as it changes) and `list` (a page of the events it
  emitted): a `Host` reads a key's state now (`Host::view`), and a story checks a key's state and what it emitted.
  Nor who reads: upstream's `validate` judges each read through an Api by its caller (the bank's `mustOwn` on
  `AccountSummary`, agents only on `AccountActivity`, a customer's own `CustomerDashboard`), and a read here
  has no caller to judge (`Host::view`, `Effects::view`, a story's view steps), so a view says nothing of who
  may read it. A query does: its handler reads who asks (`Ask::get`), as the bank's `CustomerAddress` and
  `AccountMovements` do.
- Of streams: reads through an Api (`peek`, `watch`, `events`, `list` and their `validate`), and a key type a
  writer must share (keys are strings here).
- Of telemetry: the spans of what is not ported (an Api's reads and the trace a live read carries to the server,
  `Domain.rewritten`); batches of several inputs (each projection input is a batch of one, so
  `domain.correlation_id` is always set and `domain.batch` is 1); a span per replay of a saga run (a run is one
  span here, across its waits, where upstream's workflow replays it); the folds of a rewrite's rebuild of the
  views. A run that died counts `defect` in `domain.runs`,
  where upstream's reads only a failure's tag and counts `ok`; a policy's or saga's run interrupted when the story
  ends is not counted. No exporter: a `Tracer` and a `Meter` are where an OpenTelemetry SDK plugs in.

### Out of scope

Besides what is above, these of upstream's `Verify` and explorer are left out, each for its reason:

- **Command values a solver picks** (Explore.ts): upstream's explorer reads the TypeScript of `decide` and
  `evolve` and asks a solver for the command values that take a sequence down each path. Here the search sends
  the values `Verify::commands` lists, and every value is the prover's: a proof decides each command over every
  input, and a command it breaks a rule with joins the search. Picking values by path takes a reader of Rust's
  `decide`, a second prover beside `alchemy-domain-prove`.
- **`allow.skipped`**: upstream's explorer leaves out a policy it cannot follow until it is allowed by name; the
  port's search runs every policy, so none is left out.
- **Disagreements between the explorer and the code** ("a model that does not do what the explorer read is not
  verified"): upstream checks its TypeScript reader against the code it read. The port's search runs the code,
  and what the prover does not follow is `NotTranslated` at the line.

### Planned

What upstream has, checked at its HEAD, that would make a DDD test better and is not ported yet, ranked by
gain per risk. Each is a feature to build, not a shortcut in what is ported. The prover's are in
[prove/docs/short-of-upstreams-prover.md](../prove/docs/short-of-upstreams-prover.md).

1. **Coverage in `Verify`'s report** (upstream's `outcomes`, `reached`, `endings`, `failures`, `idle`,
   `unstarted` and `dead`; Explore.ts, Explore/internal/ModelSearch.ts): each event or rejection a command can
   produce, each saga ending and each state variant, with the shortest sequence that reaches it, or "not
   reached"; the commands no sequence gets accepted. Design: count them as the search runs, and list them in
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
   upstream lets it pass when allowed. Design: `Verify::allow_truncated()`. S.
