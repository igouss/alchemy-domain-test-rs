# alchemy-domain-test-wasm

The Story runtime of `alchemy-domain-test` (the Rust port of `@alchemy.run/domain`'s testing framework),
compiled to WebAssembly, for models defined in JavaScript. Aggregates, commands, views, policies,
projections, streams, sagas, signals and external operations are named at run time; their states, events,
commands, rejections and replies are JavaScript values; `decide`, `evolve`, `reply`, a view's `keyOf` and
`evolve`, a policy's `react`, a projection's `project`, a saga's `run` and the adapters of real calls are JavaScript callbacks.

The stories run on the library's own runtime: `src/runtime` (tasks, the driver, `Effects`), `src/story`
(the step runner, `explore.rs`'s replay of every order of concurrent work, `expected.rs`'s matching,
`report.rs`'s failure report). A model also runs outside a story, driven by its caller: `createHost` is
the library's `Host` (`src/host`, upstream's `InMemory` platform with its `Control`). The binding only translates.

## Build and run

```sh
wasm/build.sh          # cargo build --release --target wasm32-unknown-unknown, then wasm-bindgen into wasm/pkg (and wasm/pkg-test)
node wasm/smoke.mjs    # the smoke test: plain Node, no other packages (its topics are wasm/smoke/*.mjs)
```

`build.sh` finds the `wasm-bindgen` CLI on `PATH` (or in `~/.cargo/bin`), checks that it has the version the crate pins (`=0.2.130` in
`Cargo.toml`), builds, and generates the glue with `--target experimental-nodejs-module`: `wasm/pkg` is
an ES module for Node (`import { defineModel, runStory } from "<repo>/wasm/pkg/alchemy_domain_test_wasm.js"`),
which reads the `.wasm` file next to it when it is imported. `PROFILE=debug wasm/build.sh` builds unoptimized.
`wasm/pkg` is generated: it is not checked in.

`build.sh` then builds the crate again with its `test-panic` feature, into `wasm/pkg-test` (with a target
directory of its own, `target/wasm-test-panic`, so that neither build undoes the other). Only that build
exports `testPanic(message)`, which panics: the smoke test (`wasm/smoke/panics.mjs`) checks the panic hook on it, as a module instance of
its own, and checks that `wasm/pkg` exports no such function. `wasm/pkg-test` is not checked in either.

The crate is a member of the repository's Cargo workspace. `cargo test` and `cargo clippy --all-targets` at
the root still build and check only the library; check this crate with
`cargo clippy --manifest-path wasm/Cargo.toml --target wasm32-unknown-unknown`.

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
| `Driven` | Internal: a future of the module (a story's run, a host's `settle`, a wait for a saga's result) that `js/runtime.js`'s `drive` polls. |

### Values

Every value that crosses into the runtime (states, events, commands, rejections, replies, call arguments
and answers, saga inputs and results, signal values, services) is **JSON data**. The runtime keeps its
JSON text (`JSON.stringify`), so:

- A callback always gets a fresh copy (`JSON.parse`): mutating it changes nothing the runtime keeps.
  Class instances arrive as plain objects, `Date`s as strings, `undefined` fields are gone. A shim that
  needs decoded values (Schema classes, `DateTime`) encodes what it hands over and decodes what it gets,
  as upstream's runtime encodes events and states.
- `undefined` is kept as `undefined` (a reply of a command with none, a saga's result). A value
  `JSON.stringify` refuses (a `BigInt`, a cycle) fails where it is handed over; a function or a symbol too.
- **Equality** is equality of the JSON text, which is what upstream does (`show(a) === show(b)` on encoded
  values). Like upstream's, it sees key order: encode both sides the same way.
- **How a value is shown** in reports: as upstream shows it. On a failure's `expected`/`actual` lines it is
  its JSON (upstream's `show`): `{"_tag":"Incremented","by":3,"total":5}`. In the step list it is upstream's
  `brief`: `Incremented { by: 3, total: 5 }`, strings quoted and clipped, nested values elided. A value's
  tag (`Message::tag`) is its `_tag` (`undefined` without one, as upstream writes it), so the report's "events
  so far" lists `_tag`s.
- **Redacted values**: a part of a value written `{"~redacted": value}` is compared by its value but shown
  as `<redacted>` everywhere (a shim marks upstream's `Redacted` values so).

A command is an object with a string `_tag`, its name. Its aggregate is the one whose `commands` lists
that name, and its instance is that aggregate's `keyOf(command)`.

### `defineModel(definition)`

```js
defineModel({
  name: "Counters",
  aggregates: [{
    name: "Counter",
    initial: { total: 0, capped: false },          // the state of an instance that recorded nothing
    commands: ["Increment", "Cap"],                // the _tags of the commands it decides; or { name, events, rejects }:
                                                   //   what it declares it decides (see decide below)
    keyOf: (command) => command.id,                // the instance a command is for: a string (or a number)
    decide: {                                      // or one function (state, command, cx) => ...
      Increment: (state, command, cx) => command.by > 10 ? { _tag: "TooBig", max: 10 }
                                                         : [{ _tag: "Incremented", by: command.by, total: state.total + command.by }],
      Cap: (state) => (state.capped ? [] : [{ _tag: "Capped" }]),
    },
    evolve: {                                      // or one function (state, event) => state
      Incremented: (state, event) => ({ ...state, total: event.total }),
      Capped: (state) => ({ ...state, capped: true }),
    },
    reply: { Increment: (state, command) => ({ total: state.total }) },   // optional; or one function
    invariants: { small: (state) => state.total < 100 },  // optional: a rewrite is refused if one breaks
    events: ["Incremented", "Capped"],             // optional: the _tags it may record; another fails what recorded it
  }],
  views: [{
    name: "Totals",
    from: ["Counter"],                             // the aggregates and views it folds
    initial: { total: 0 },                         // optional: without it the view keeps no state
    keyOf: (event, source) => source.id,           // optional; see below
    evolve: { Incremented: (state, event, cx) => ({ total: event.total }) },   // or one function
    events: ["Big"],                               // optional: the _tags it emits
    emit: { Incremented: (event, cx) => event.by > 5 ? [{ _tag: "Big" }] : [] },  // optional
  }],
  policies: [{
    name: "CapWhenLarge",
    from: "Counter",                               // the aggregate(s) or view(s) whose events it reacts to: a name or an array
    on: ["Incremented"],                           // optional: the event _tags it reacts to
    reactsTo: (event) => true,                     // optional: a further filter
    keyOf: (event, source, state) => source.id,    // optional: its key(s), as a view's keyOf (a function, or by tag or source)
    react: async (trigger, fx, run) => { ... },    // trigger: { aggregate | view, id, key, route, event, state, envelope }; run: below
  }],
  projections: [{
    name: "Ledger",
    from: ["Counter", "Move"],                     // the aggregates and views it consumes: a name or an array
    on: ["Incremented", "Moved"],                  // optional: the event _tags it consumes (default: every event)
    keyOf: { Moved: { out: (event) => event.from, in: (event) => event.to } },  // optional, as a view's
    writes: ["Card"],                              // optional: the streams it appends to
    project: (input, run) => [{ stream: "Card", event: { _tag: "Total" } }],  // what it appends for this input
    rewrite: (rewritten, run) => [{ stream: "Card", events: [] }],  // optional: follows a rewrite of its inputs
    followsRewrites: (run) => true,                // optional, with rewrite: whether this run follows rewrites (default: every run)
  }],
  streams: [{ name: "Card" }],
  queries: [{
    name: "Movements",
    paged: true,                                   // optional: it answers a page of rows at a time
    take: (run) => ({ default: 2, max: 3 }),       // optional, for a paged query: this run's page sizes (default 50, max 500)
    waitsFor: [{ projection: "Ledger" }],          // optional: the projections, views ({ view }) and streams ({ stream }) it reads; each must be the model's
    handle: (input, page, cx, run) => ({ ok: true, value: { entries: [], cursor: null } }),  // or { ok: false, error: rejection }
  }],
  decisions: [{
    name: "TransferMoney",                         // the command it decides (no aggregate takes it)
    reads: { from: "Account", to: "Account" },     // each aggregate it reads, under a name
    keyOf: (command) => ({ from: command.from, to: command.to }),  // an id per name, or an array of ids
    decide: (reads, command, cx) => [{ stream: reads.from.stream, event: { _tag: "Sent" } }],  // or a rejection
    reply: (states, events) => ({ balance: states.from.balance }),  // optional
    events: ["Sent", "Received"],                  // optional: the _tags of the events its command records
    rejects: ["InsufficientFunds"],                // optional: the _tags of the rejections it refuses with
  }],
  sagas: [{
    name: "ExecuteTransfer",
    run: async (key, input, fx, run, cause) => ({ ok: true, value: output }),   // or { ok: false, error: rejection }
    observesRuns: true,                            // optional: run traces and counts each run itself (see "Telemetry")
  }],
  externals: [{ system: "Approval", operations: ["check"] }],
  rewrites: [{
    name: "Restate",
    aggregate: "Counter",
    delete: false,                                 // optional: true removes the instance
    events: (event, input, envelope) => event,     // optional: the event to store, null to remove it
    changes: ["Deposited"],                        // optional, with events: the _tags events is given (default: every event)
  }],
  compactions: [{
    name: "BringForward",
    aggregate: "Counter",
    rollup: (state, { id, version }) => [{ _tag: "BroughtForward", state }],
    archive: (batch, run) => {},                   // optional: { id, stream, events: [{ event, envelope }] }
  }],
  build: () => ({ store: new Map() }),             // optional: what one run's handlers hold (the `run` above)
  release: (run) => {},                            // optional: called with it once the run ends
});
```

A model the library's definition checks refuse throws `INVALID` with its `DefinitionError` (`the model M is not
well defined:` and one line per problem), with upstream's text: among them, two blocks called by one name (an
aggregate and a view, a stream named like either, a query named like any of them or like an aggregate's command:
`Two entities are named 'X'`, upstream's `DuplicateName`), a query that waits for a projection, view or stream the
model does not hold (`Q waits for R, which is not in the Domain`, upstream's `UnknownWait`), and a policy or
projection whose `on` names an event none of its sources emits (`Policy P: none of S emits 'E'`, upstream's
`NoEmitter`: an aggregate emits its `events` (anything without them), a view its `events`, or without them what it
takes from its sources). Nothing waits: every read is caught up as soon as a command returns, so `waitsFor` is
checked and changes no answer. A view's `evolve` or `emit` routes that its `keyOf` does not name are refused too,
as `defineModel` reads them (`Totals.evolve.Incremented.theirs has no matching route in keyOf.Incremented`,
upstream's `UnmatchedRoute`).

The callbacks, and how the runtime calls them:

| Callback | Called | Arguments | Answers |
| --- | --- | --- | --- |
| `keyOf(command)` | when a command is built (a `When` step, `fx.send`, `fx.schedule`) | the command | its instance's id |
| `decide` | for each command sent | `(state, command, cx)`, `cx = { now, commandId, version, services, span }`: the clock in epoch ms, the id the command was sent under (its events' envelopes carry it), the instance's version before the command (`0` for a new one), the services `Provide` steps provided, by key, and the decide span's context (see "Telemetry"; `undefined` without a tracer) | an **array** of events to record, or anything else but `undefined`/`null`: the rejection. A command listed as `{ name, events, rejects }` declares what it decides: an event or a rejection whose `_tag` its list lacks fails what sent the command (upstream's `UndeclaredDecision`: `DefinitionError: Counter.decide.Cap returned 'X', which Cap does not declare in events`, `... in rejects`), judged before the aggregate's `events`, and nothing commits. A list it omits allows any |
| `evolve` | for each event recorded, history included | `(state, event, envelope)`, `envelope = { id, stream, seq, at, commandId, correlationId }` (`at`: the commit time in epoch ms, the story's clock for history; `correlationId`: the flow the event belongs to, the story command's id kept by every command a reaction to it sends, the `commandId` for history) | the next state |
| `reply` | after a command is accepted | `(state after, command)` | the reply; `undefined` without a `reply` (or a case for the command) |
| view `keyOf` | for each event of a `from` source the view consumes | `(event, source, state, envelope)`, `source = { aggregate \| view, id }`, `state`: a view source's state after the event, else `null`, `envelope` the event's, as `evolve`'s (a view's emitted event's: `View/key`, the emission's number, and the ids of the command the emitting key folded) | a key, `{ key, route }`, or an array of them (`[]`: none) |
| view `evolve` | for each key (and route) the event goes to, when the view has an `initial` | `(state, event, cx)`, `cx = { key, route, source, state, envelope, at }` (`state`: a view source's state, else `null`; `envelope` as `keyOf`'s; `at` its commit time) | the key's next state |
| view `emit` | after `evolve`, for each key (and route) | `(event, cx)`, `cx` as `evolve`'s plus `before` and `after` | an event, an array of them, or nothing |
| `reactsTo` | for each event of `from` that passes `on` | `(event)` | truthy to react |
| policy `keyOf` | for each event it reacts to | as a view's `keyOf` (a function, or routes, by tag then by source name) | a key, `{ key, route }`, or an array of them: the policy runs once per key and route, triggers for one key in order, one at a time (upstream's policy `key` / `keyOf`); without an entry, the source's id |
| `react` | for each event it reacts to, after it commits (or a view emits it), as a task of the runtime | `(trigger, fx, run)`, `trigger = { aggregate \| view, id, key, route, event, state, envelope }` (`key` and `route` as its `keyOf` named them, `envelope` as a view `keyOf`'s) | a promise (or a value): a rejection or a throw is a defect, and the story fails with `a policy or projection failed: ... died: <String(error)>` |
| projection `keyOf` | for each event of a `from` source it consumes | as a view's `keyOf` (a function, or routes, by tag then by source name) | a key, `{ key, route }`, or an array of them; without an entry, the source's id |
| `project` | for each key (and route) an event it consumes goes to, as the event commits, history included; one input at a time | `(input, run)`, `input = { key, route, source, event, state, envelope, position }` (`envelope` as `evolve`'s, of the source's event: `View/key` and the emission's number for a view's; `position`: the input's place in its key's log, from 1, shared by routes to one key) | nothing, or an array of writes to the input's key, applied in order: `{ stream, event }` appends an entry, and `{ stream, events }` replaces what was appended to that stream for the input (as a `rewrite`'s answer; an append just before it included), as upstream's `Stream.append` and `Stream.rewrite` may be called in either handler. A throw is a defect: the story fails with `a policy or projection failed: projection ... died: <String(error)>`. An append to a stream the projection does not list in `writes` is one too |
| projection `rewrite` | for each input a rewrite changed (its event, a view source's state, or its routes to the key) or removed, in order per key, after views are rebuilt: a new row of the key's input log, an input per route the key had or has (an event a rewrite newly gives a key goes to its `project`, an ordinary input, as upstream's in-memory platform takes it) | `(rewritten, run)`: as `project`'s input, with `before` and `after` in place of `event` (`undefined` where the key was not given the event on that route before, or is no longer); `state`: a view source's state now (`undefined` for an event that is gone); `position`: the row's, after every input the key was given before | nothing, or an array of writes, applied in order: `{ stream, events }`, the events that take the place of what it appended to that stream for the input (entries keep their seq; extra ones go; extra events are appended), or `{ stream, event }`, an entry appended after every entry the key has. A rewrite reaches a projection that consumes an event it may change (a `_tag` in its `changes`; every event of its aggregate, for one that deletes or has no `changes`), from its aggregate or from a view that takes such an event (each event a view declares, or every one, may change then), by each consumer's `on` tags (a view's: the tags it has an `evolve` or `emit` entry for, or declares). A projection a rewrite reaches in a run that does not follow rewrites (no `rewrite`, or `followsRewrites` says no) refuses the model as the run builds its handlers: `runStory` and `createHost` reject with `INVALID` and upstream's `MissingRewriteHandler` (`the model M is not well defined:\n  - R changes events P is given, and P has no rewrite handler: ...`), one line per rewrite and projection |
| projection `followsRewrites` | once per run, as the run builds its handlers | `(run)` | truthy when that run follows rewrites with `rewrite` (upstream's implementation, built per run, has a `rewrite` handler or not); without it, every run of a projection with `rewrite` does. Given without `rewrite`, `defineModel` throws `INVALID` |
| aggregate `invariants` | when a rewrite has refolded an instance (not for a delete), as upstream's Story calls them | `(state)` | truthy when it holds; a rewrite one does not hold refuses (`InvariantBroken`) |
| rewrite `events` | for each stored event of the instance whose `_tag` is in `changes` (every one without it), and each such copy views were given (a compaction's removed events too) | `(event, input, envelope)`: `input` the rewrite's value (`{_tag, ...fields}`), `envelope` as `evolve`'s | the event to store (the same one keeps it), or `null` to remove it; `undefined` fails the rewrite with upstream's `InvalidRewrite` (`DefinitionError: R returned nothing for E: return the event to keep it, another event to replace it, or null to remove it`), and nothing changes |
| compaction `rollup` | when an instance compacts | `(state, { id, version })` | the roll-up's events; folding them from `initial` and from the state must give the state back, or the compaction is refused (`CompactionLossy`) |
| compaction `archive` | after the roll-up checks, before the replaced events are removed | `({ id, stream, events: [{ event, envelope }] }, run)` | nothing; a throw is a defect, and nothing is removed |
| decision `keyOf` | when a decision's command is routed | the command | `{ name: id }` or `{ name: [ids] }` for each name in `reads` |
| decision `decide` | when its command is sent | `(reads, command, cx)`: under each name, `{ id, stream, state, version }` (an array of them for an array of ids); `cx` as an aggregate's, but for `version`: each read has its own | an array of `{ stream, event }`, each recorded on the instance with that stream (one whose `stream` is none it read fails what sent the command with upstream's `UnreadRecord`, ``DefinitionError: Transfer returned <its event's _tag>, which is not an event recorded with a read instance's `record` ``; each event whose `_tag` the decision's `events` lacks, and a rejection its `rejects` lacks, fails it as an aggregate's command does; each in the order answered, and nothing commits), or a rejection |
| decision `reply` | after its events commit | `(states, events)`: each instance's state after the events, under its name; every event in the order recorded | the reply |
| query `take` | once per run of a paged query, as the run builds its handlers | `(run)` | `{ default, max }` (each optional, rounded down, at least 1), or `undefined`: upstream's 50 and 500. A `Query` step's `take` is clamped to the run's. Given for a query that is not `paged`, `defineModel` throws `INVALID` |
| query `handle` | for each `Query` step | `(input, page, cx, run)`: `page = { after, take }` for a paged query (`take` clamped), else `undefined`; `cx = { now, services, views, states, open }`: the provided services by key, every view key's and aggregate instance's state, by name then key, `open(sealed)`, which opens a sealed value as `fx.open` does, and `span`, the query span's context (see "Telemetry") | `{ ok: true, value }` (a paged query: `value = { entries, cursor }`, `cursor` a string or `null`), or `{ ok: false, error: rejection }`; a throw is a defect |
| saga `run` | when a run starts (`Start` step, `fx.start`) | `(key, input, fx, run, cause)`, `cause = { correlationId, trace? }`: what started the run, upstream's `RunCause` (its flow, and the span it was started in when a tracer records one) | a promise of `{ok: true, value}` (Completed) or `{ok: false, error}` (Rejected); a rejection or a throw: Died; `return fx.interrupted()`: Interrupted. Once the run is interrupted (`fx.interrupt`, a host's `interrupt`), the wait it is in (`fx.wait`, `fx.waitFor`, `fx.sleep`, `fx.call`, `fx.result`), or its next one, rejects with `INTERRUPTED`: it stops there, undoes what it did (upstream's compensations), and ends with `fx.interrupted()`. An interrupted run that returns `{ok: true, value}` still ends Interrupted (upstream's engine interrupts it as it exits); a rejection or a death outranks the interruption |
| `build` | once per run of the model (each order of concurrent work a story explores), as the run builds its handlers | `()` | what the run's policies, projections, queries, sagas and compactions hold, given to each as its last argument (`run`): no run sees another's. A throw rejects the run (`code: "CALLBACK"`). Without `build`, `run` is `undefined` |
| `release` | once a run that built ends | `(run)`, what `build` made for it | nothing; a throw rejects the run (`CALLBACK`). `release` without `build` is `INVALID` |
| adapter | for each call to an operation that is not stubbed | `(args)`; one given as `{ call, observesCalls: true }`: `call(args, span)`, `span` the context of the span the calling task runs in (see "Telemetry") | a promise of `{ok: true, value}` or `{ok: false, error}`; a rejection or a throw: the call died (defect `String(error)`) |

A callback given as an object of functions is looked up by the event's or command's `_tag`. An aggregate's
`evolve` must have a case for every event it records. A view's handlers are looked up as upstream's are: by
the event's `_tag`, then by the source's name; a case may itself be an object of functions by route. A view
consumes an event when its `evolve` or `emit` has a case for it, or `events` lists it. A view's `keyOf` is a
function, or an object of named routes (each a function of `(event, source)` to keys); without it the key
is the source's id. What a view emits is upstream's rule: without `events`, each event its `evolve` folds;
with `events`, what `emit` answers, or the event itself when `events` lists it. An emitted `_tag` `events`
does not list fails the story (`DefinitionError: ... emitted ..., which it does not declare in events`).

`keyOf`, `decide`, `evolve`, `reply`, a view's `keyOf` and `evolve`, and `reactsTo` are synchronous
and pure: they run inside the runtime's commit. If one throws, or answers with something it may not, the
runtime goes on with a neutral answer (no events, the state unchanged) and the run **rejects** with that
error (`code: "CALLBACK"` or `"INVALID"`): nothing it did after counts. They must not call `fx`.

`defineModel` checks the definition and builds the Rust model (`Model::builder(..).aggregate::<..>()...build()`,
whose own checks apply). It throws `NOT_PORTED` for what the port does not have (see below).

### `Fx`: what policies and sagas act through

Every method returns a promise. The runtime performs the requests together, in the order they were
made, each inside the task's own turn (see "Async handlers" below): `Promise.all` over two `fx.call`s
leaves both calls pending for the story to answer, in any order.

| Method | Resolves with |
| --- | --- |
| `fx.send(command, services?, options?)` | `{ok: true, value: reply, stream: "Counter/c-1", version, events, commits: [{stream, version}]}` (`events`: what it committed, in the order recorded) or `{ok: false, error: rejection}`. `options.commandId`: an id of the handler's own to send it under (upstream's `send(command, { commandId })`): sent again under it, the command answers its first receipt; another command under it fails `{_tag: "CommandIdReused", commandId}`; without it, the id is derived. `commits` has each stream the command was decided on (a decision's: every instance it read, in the order they commit); `stream` and `version` are the first's, as upstream's. `services` (`{key: value}`): what the caller provided around the send (upstream's request context); they reach the command's `decide` over the story's provided ones |
| `fx.call(system, operation, args)` | `{ok: true, value}` or `{ok: false, error}`. A stubbed call waits for the story's `Answer` step; one answered `Die` ends the task with that defect (the promise never settles). |
| `fx.schedule(command, { at: millis } \| { after: millis }, plus an optional commandId, services?)` | `{commandId, at}`. The command is sent when the clock reaches `at`. Scheduling under a `commandId` the instance already has replaces that command, pending or already run; without one the command gets an id derived as a send's, and replaces nothing. A decision's command cannot be scheduled: the task dies `<decision> cannot be scheduled`, as upstream's decision client does. |
| `fx.state(aggregate, id)` | the instance's state now |
| `fx.view(view, key)` | the key's state now, or `undefined` when no event reached it |
| `fx.unschedule(aggregate, id, commandId)` | `{ok: true}`, or `{ok: false, error: {_tag, aggregate, id, commandId}}` with `_tag` `AlreadyExecuted` (it ran first), `AlreadyCancelled` or `NotScheduled` |
| `fx.start(saga, key, input)` | `undefined`; nothing when a run with this key was started already |
| `fx.signal(saga, key, signal, value)` | `undefined`: completes the signal for that run, which gets it when it waits (or at once if it does) |
| `fx.status(saga, key)` | where the run is: `{_tag: "NotStarted" \| "Running" \| "Interrupted"}`, `{_tag: "Completed", result}`, `{_tag: "Rejected", rejection}` or `{_tag: "Died", defect}`, `defect` the value the run threw (or rejected with, or its adapter's call died with), itself, or the runtime's text for a defect of its own |
| `fx.result(saga, key)` | once the run ends (a run not started yet is waited for too): `{ok: true, value}` or `{ok: false, error}`. A run that dies ends the waiting task with the run's own defect, as upstream's `Run.result` does; one interrupted rejects with `INTERRUPTED` (upstream's `Run.result` is interrupted). |
| `fx.interrupt(saga, key)` | `undefined`: the run stops where it waits (upstream's `run.interrupt`); a run not started, or ended, is left as it is |
| `fx.interrupted()` | never settles: the task ends interrupted (upstream's `Effect.interrupt`). A saga run ends `{_tag: "Interrupted"}`, which is no death (a story need not assert it); a policy's reaction fails the story with `a policy or projection failed: policy P ← E (S#n) was interrupted` |
| `fx.sleep(ms)` | `undefined`, once that much time has passed on the story's clock |
| `fx.wait(signal)` | in a saga: the signal's value, however long it takes |
| `fx.waitFor(signal, ms)` | in a saga: `{ok: true, value}`, or `{ok: false}` once `ms` has passed |
| `fx.now()` | the clock, in epoch milliseconds |
| `fx.shred(subject)` | nothing. Shreds the subject's key in the story's vault: nothing sealed for them opens afterwards |
| `fx.open(sealed)` | `{ok: true, value: {value}}` with what a sealed value (`{subject, box}`) holds, `{ok: true, value: null}` once its subject is shredded, or `{ok: false, error: {_tag: "VaultError", subject, reason}}` for a box the story's vault did not seal |
| `fx.seal(subject, value)` | `{subject, box}`: the value sealed as the story's vault seals what a command carries |
| `fx.settle(value)` | `value` with each sealed value in it still plain (`{subject, box: "plain.<json>"}`) sealed, as the runtime seals what a command carries as it arrives (upstream's internal `vault.settle`); one already sealed stays as it is |
| `fx.rewrite(aggregate, id, rewrite, input, { rewriteId? })` | `{ok: true, value: {stream, aggregate, id, rewriteId, changed}}`, or `{ok: false, error: {_tag: "InvariantBroken", aggregate, id, rewrite, invariant}}`. Every view and projection has followed the rewrite when it resolves. `rewriteId` (upstream's `Rewrite.Options`) names the run on its instance: a run under an id the instance has seen changes nothing and answers the first receipt. Without one the run's id is derived from the task, so a saga step run again rewrites once |
| `fx.compact(aggregate, id, compaction)` | `{ok: true, value: {stream, version, compacted}}`, or `{ok: false, error: {_tag: "CompactionLossy", aggregate, id, compaction}}` |

Two members are not requests: `fx.span`, the context of the span the reaction or the run runs in
(`undefined` without a tracer), and `fx.within(span)`, an `Fx` whose requests are made inside a span the
handler opened in that one (its context, minted by the story's tracer): what they send, schedule, call,
rewrite or compact is that span's child, and a saga run they start links to it (the library's
`DynEffects::in_span`). See "Telemetry".

A request the model cannot serve (an unknown aggregate, a command no aggregate takes) rejects its promise
with `code: "INVALID"` (`"CALLBACK"` when the aggregate's `keyOf` throws); the handler may catch it, or
let it end the task as a defect.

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
| `When` | `command`, and `commandId` (optional): the id it is sent under, else `story:<step>`. Sent again under it, a command answers its first receipt and runs nothing again; another command under it is rejected `{_tag: "CommandIdReused", commandId}`, which a `Rejected` step asserts |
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
| `Rewrite` | `aggregate, id, rewrite, input` (`{_tag, ...fields}`): runs it under the id `story:<step>`; a refusal fails the story `Rewrite: <message>`. A `Then` after it sees what commits after it, and what was new before it |
| `Compact` | `aggregate, id, compaction`: a refusal fails the story `Compact: <message>`; the roll-up is new to a `Then` |
| `Shred` | `subject`: shreds the subject's key in the story's vault |
| `Probe`, `Loose` | `NOT_PORTED` |

Keys and ids are strings (a number is written as one). Saga keys too: a shim turns upstream's refs into ids.

### Telemetry

A story given `tracer` or `meter` records the spans and metrics of the library's telemetry (the root
README, "Telemetry") through them; without them it records nothing. The JavaScript tracer owns span
identity: `start` answers the context it minted, and every later call names the span by it.

| Function | Called | Arguments |
| --- | --- | --- |
| `tracer.start(span)` | as the runtime starts a span | `span = { name, kind, parent, links, attributes, at }`: `name` as upstream names it (`Domain.decide Wallet.Debit`), `kind` `"internal" \| "server" \| "client" \| "producer" \| "consumer"`, `parent` a context or `undefined` (a root), `links` `[{ context, attributes }]`, `attributes` by key, `at` the story's clock in epoch ms. Answers the span's context, `{ traceId, spanId, sampled }` |
| `tracer.attribute(context, key, value)` | as the runtime (or a handler, through the library's `annotate`) sets one | the span's context, the key, the value |
| `tracer.event(context, name, at, attributes)` | for each event a decide commits | the event's tag, its commit time, `{ "domain.seq": n }` |
| `tracer.end(context, at, exit)` | once per span | `exit`: `{_tag: "Success"}`, `{_tag: "Failure", error}`, `{_tag: "Defect", defect}` (each a string) or `{_tag: "Interrupted"}` (still open when the run ended) |
| `meter.add(name, value, attributes)` | for each counter update | upstream's metric name (`domain.commands`), the amount, its attributes (`{ "domain.aggregate": "Wallet", ... }`, string values) |
| `meter.record(name, value, attributes)` | for each histogram observation | likewise (`domain.lag`, milliseconds) |

An attribute's value is a string, a number (integers too, never a `BigInt`), a boolean, or an array of
strings (`domain.correlation_ids`). Every order of concurrent work a story explores is recorded, each its
own traces. A handler is given the span it runs in, for its own annotations to land on: `decide`'s and a
decision's `cx.span`, a query's `cx.span`, and `fx.span` in a policy or a saga. If a telemetry
function throws (or `start` answers something that is not a context), nothing more is forwarded, the spans
started meanwhile are not recorded (handlers are given none), and the run rejects with that error
(`code: "CALLBACK"`, `the tracer's start threw: ...`) when the runtime next yields.

- `options.parentSpan` (a context the tracer knows): the span the story runs in (the library's
  `Story::continuing`). What its steps start continues it: a `When`'s send, a query, a rewrite, a
  compaction; a saga run a `Start` step starts links to it. Without it each starts a trace of its own.
- **Blocks that observe themselves** (the library's `SagaSpec::observes_runs` and
  `DynStory::adapt_operation_observing`). A saga given `observesRuns: true` traces and counts each run
  itself, as upstream's `Saga.toLayer` does: the runtime records no `Domain.saga` span and no `domain.runs`
  for it, and its `run` reads what started the run from `cause`. What the run sends inside its own span goes
  through `fx.within`, and `fx.span` is `undefined`. An adapter given as `{ call, observesCalls: true }`
  traces and counts each call itself, as upstream's `ExternalSystem.toLayer` does: the runtime records no
  `Domain.external` span and no `domain.external.calls` for its calls, and `call` is given the span of the
  task making the call, for its own span to continue. A stubbed call is still recorded by the runtime.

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
| `INVALID` | a step, an option or a definition of the wrong shape, or a name the model does not have. Step errors start with `step <n> (<Tag>): `. |
| `NOT_PORTED` | a feature of `@alchemy.run/domain` the port does not have: the message is `not ported: <feature>` |
| `CALLBACK` | a synchronous callback threw (its error is the `cause`) |
| `PANIC` | the Rust code panicked: the message is the panic's. The module cannot be used again; later calls throw `PANIC` too. |

A wait of a saga run that is interrupted rejects with `code` `INTERRUPTED` (see the saga `run` row); it is
the handler's to catch, and never what `runStory` rejects with.

### `createHost(model, options)`: a model outside a story

A `Host` is the library's `Host` (the root README, "Running a model outside a story"), through its
`DynHost`: the model `defineModel` built, run on the same runtime and the same operations a story's steps
use, driven by its caller (a server, a REPL, a test that is not a story). Upstream's `InMemory` platform
with its `Control`, minus its real-clock mode: the host's clock moves only when its caller moves it.

`options`: `{ adapters?, tracer?, meter?, parentSpan?, telemetry?: { views? }, services?: { key: value }, start? }`.
`adapters`, `tracer`, `meter` and `parentSpan` are `runStory`'s (observing adapters too); `telemetry.views: false`
(upstream's, as a model is hosted) leaves out each view's fold span (`Domain.view V`), and anything but a boolean
throws `INVALID`. `services` are given to every
call, as a `Provide` step's are; `start` is when the clock starts (epoch millis or an RFC 3339 string;
2026-01-01T00:00:00Z without it). A host has no stubs: `stub` throws `INVALID`, and a call to an operation
without an adapter dies (a policy's death is one of `failures()`, a saga run's one of `deaths()`). The
model's `build` runs once, here; `close()` hands what it made to `release`.

Nothing a command causes runs until `settle()`: the policies, saga steps and due commands that are ready
run in the order they were queued, each JavaScript handler holding its turn as in a story ("Async
handlers" below), and the adapters' calls are awaited, until nothing is left. Policies and sagas act
through the same `Fx` (its clock is the host's, its vault the host's). Values cross as they do for
`runStory`. Each method's `options` may give `services` (`{key: value}`, over the host's, as a command's
middleware would provide them) and `parentSpan` (the span the call is made in; the host's `parentSpan` by
default).

| Method | Answers |
| --- | --- |
| `send(command, { commandId?, services?, parentSpan? })` | `{ok: true, value: reply, stream, version, events, commits}` (as `fx.send`'s), or `{ok: false, error}`: its rejection, or `{_tag: "CommandIdReused", commandId}` for another command under an id an instance accepted (not applied). Sent again under its id it answers its first receipt, with its events as they are now. Without `commandId` the host derives `host:1`, `host:2`, ... |
| `schedule(command, { at \| after, commandId?, services?, parentSpan? })` | `{commandId, at}` (`at`, epoch millis, or `after`, millis on the clock). It fires as the host settles once the clock reaches it. Under a `commandId` the instance has, it replaces that command |
| `unschedule(aggregate, id, commandId, { parentSpan? })` | `{ok: true}`, or `{ok: false, error: {_tag, aggregate, id, commandId}}` with `_tag` `NotScheduled`, `AlreadyCancelled` or `AlreadyExecuted` |
| `state(aggregate, id)`, `version(aggregate, id)`, `events(aggregate, id)` | the state now (`initial` when it recorded nothing); its last event's number (0); `[{seq, event}]`, with gaps a rewrite or a compaction left |
| `view(view, key)` | the key's state now, or `undefined` when no event reached it |
| `entries(stream, key)` | `[{seq, at, event}]`, every entry appended to the key, in order |
| `query(query, input, { after?, take?, services?, parentSpan? })` | `{ok: true, value}` (a paged query's `{entries, cursor}`; `after` and `take` as a `Query` step's page), or `{ok: false, error}` with its refusal of the caller |
| `rewrite(aggregate, id, rewrite, input, { rewriteId?, parentSpan? })` | `{ok: true, value: {stream, aggregate, id, rewriteId, changed}}`, or `{ok: false, error: {_tag: "InvariantBroken", ...}}` (as `fx.rewrite`'s). Every view and projection has followed it when it returns. A run under a `rewriteId` the instance has seen changes nothing and answers the first receipt |
| `rewritten(receipt)` | `{ok: true}` when everything built from the instance reflects the rewrite `receipt` names (it does once `rewrite` returns), or `{ok: false, error}`: `{_tag: "NeverRan", stream, rewriteId}`, or `{_tag: "Untaken", stream, rewriteId, failures}` when a view or projection failed taking it |
| `compact(aggregate, id, compaction, { parentSpan? })` | `{ok: true, value: {stream, version, compacted}}`, or `{ok: false, error: {_tag: "CompactionLossy", ...}}` |
| `start(saga, key, input, { services?, parentSpan? })` | `{saga, key}`; starting a run under a key twice runs it once, with the first input |
| `status(saga, key)` | as `fx.status`'s |
| `result(saga, key)` | a `Promise` of `{ok: true, value}` or `{ok: false, error}` once the run ends, which it does as the host settles: await it beside `settle()` (or after it). It rejects `DEFECT` when the run dies, and `INTERRUPTED` when it was interrupted |
| `signal(saga, key, signal, value)` | `undefined`; the run goes on as the host settles |
| `interrupt(saga, key)` | `undefined`; the run stops where it waits as the host settles (as `fx.interrupt`) |
| `now()`, `nextWake()` | the clock, in epoch millis; when the next scheduled command, saga sleep or wait's timeout falls due (`undefined`: nothing waits on the clock) |
| `setClock(at)`, `advance(ms)` | move the clock (`at` as `start`): `setClock` answers `{ok: true}` or `{ok: false, error: {_tag: "ClockMovedBack", now, at}}`. What falls due runs on the next `settle()` |
| `settle()` | a `Promise` of `undefined` once the model is idle |
| `failures()`, `deaths()`, `commits()` | upstream's `Control`: each failure so far as text (a policy's reaction, a scheduled command or a projection's handler that died); `[{saga, key, defect}]` (`defect` as `fx.status` answers it); `[{stream, seq}]` in commit order |
| `close()` | `undefined`: releases what `build` made. Every later call throws `INVALID` |

An adapter or a handler may call the host while it settles (a `settle()` from inside one rejects
`INVALID`: units never run inside one another). Failures that are
not the model's answer throw (a `Promise` rejects) with a `code`: `INVALID` (a name the model does not
have, an option of the wrong shape, a host that is closed, `close()` while a `settle()` or a `result()`
it returned is pending); `DEFECT`, upstream's die (nothing in the model decides a command, a decision's
command scheduled, an event its aggregate does not declare, a query's handler that died, a saga run that
died, a model that did not settle: a policy or saga that loops); `CALLBACK` (a callback threw; `INVALID` when
it answered what it may not): one the runtime called (all but the `keyOf` a `send` or a `schedule`
calls as it reads its command) halts the host, and every later call that runs the model throws it;
`PANIC`. A telemetry function that throws
fails the call that reached it (what the call did stands) and every later call that runs the model or
records telemetry, with its error; reads go on.

### From upstream's `Story` to this API

| Upstream | Here |
| --- | --- |
| `Story.make(Model, { layer, stub })` | `defineModel(...)` once per model, its `build` building the Layer for each run (the implementations its `react`, `project`, `handle` and `run` callbacks are given), then `runStory(model, { stub, adapters }, steps)` per story |
| `Story.given(ref, ...events)` | `{ _tag: "Given", aggregate: ref.aggregate, id: ref.id, events }` |
| `Story.when(command)` | `{ _tag: "When", command }` |
| `Story.then(ref, ...expected)` | `{ _tag: "Then", aggregate, id, events }`; `Story.anyOrder(...)` / `Story.inOrder(...)` → `anyOrder([...])` / `inOrder([...])` |
| `Story.rejected(r)`, `Story.replied(v)` | `{ _tag: "Rejected", rejection }`, `{ _tag: "Replied", reply }` |
| `Story.state(ref, partial)` / `(ref, fn)` | `{ _tag: "State", ..., partial }` / `check: (s) => { try { fn(s); return true } catch { return false } }` |
| `Story.view(view, key, partial \| fn \| Story.none)` | `{ _tag: "View", view, key, partial \| check \| none: true }` |
| `Story.call([tag,] op, args)` | `{ _tag: "Call", tag, system, operation, args \| check }`: plain-JSON `args` as they are, anything else as a `check` running upstream's partial match |
| `Story.succeed / fail / die([tag,] op, x)` | `{ _tag: "Answer", tag, system, operation, exit: { _tag: "Success", value } / { _tag: "Failure", error } / { _tag: "Die", defect } }` |
| `Story.returned / failed([tag,] op, x)`, `Story.died([tag,] op)` | `{ _tag: "Returned", ..., expected: { _tag: "Success", value } / { _tag: "Failure", error } / { _tag: "Died" } }` |
| `Story.emitted(view, key, ...events \| fn)` | `{ _tag: "Emitted", view, key, events \| check }` |
| `Story.clock(at)`, `Story.advance(by)` | `{ _tag: "Clock", at }` (millis or a string), `{ _tag: "Advance", by: millis }` |
| `Story.provide(Tag, value)`, `Story.provideWith(Tag, make)` | `{ _tag: "Provide", key: Tag.key, value }`, `{ _tag: "Provide", key, make }` |
| `Story.start / signal / saga` | `Start` / `Signal` (`signal`: the deferred's name) / `Saga` |
| `Story.streamed(Stream, key, ...events)` | `{ _tag: "Streamed", stream, key, events }` |
| `Story.query(Query, input, expected?, page?)` | `{ _tag: "Query", query, input, page, rows \| partial \| check }` |
| `Story.rewrite(ref, rewrite)` | `{ _tag: "Rewrite", aggregate, id, rewrite: rewrite._tag, input }`; a `quietly` rewrite or compaction is refused by the shim (the story dies `not ported: Story.quietly ...`): the binding's `Rewrite` and `Compact` steps take no `quiet`. Upstream's `quietly` is `@internal`, used only by Verify (`Verify/internal/Histories.ts`, which runs upstream's own Story) |
| `Story.compact(ref, Compaction)` | `{ _tag: "Compact", aggregate, id, compaction }` |
| `Story.shred(subject)` | `{ _tag: "Shred", subject }` |
| `Story.probe`, `loose` | `NOT_PORTED` |

The failure report is the library's, written in the binding's `Upstream` dialect (`wasm/src/dialect.rs`,
the library's `DynStory::dialect`): values as upstream's `show` and `brief`, groups as `anyOrder(..)`/`inOrder(..)`,
the hint `wrap them in Story.anyOrder(...)`, how a real call ended as `{"_tag":"Success","value":..}`, and
upstream's step names. The report's layout (the step list, "events so far") is the library's. A state or view
checked with `check` fails with `<label> does not pass the check\n  actual   <state>`.

## How the hard problems are solved

### Sealed values

A sealed value is upstream's `{subject, box}`: its box is `plain.<json>` until a command carries it in, and
`clear.<json>` once the story's vault (upstream's `VaultTest`) has sealed it. A value's `Message` visit is a walk
of its JSON for every `{subject, box}` object (exactly those two string fields, as upstream's `findPlain` reads
them): the library's runtime seals each command through it as it arrives, as it does a Rust one, and each
`plain.` box goes through the library's `Seal` and becomes `clear.`. An event that still holds a `plain.` box is
never stored (upstream's `Unsealed`): the library checks it through the same walk. Opening reads
the box into the library's `Sealed` and opens it with the story's vault (`wasm/src/sealed.rs`). The prefixes are the
binding's edge only: the library holds how a value is held as a type.

### 1. A host of the library's dynamic layer

The library's runtime, story runner and explorer work on its dynamic layer (`alchemy_domain_test::dynamic`):
values are `Val`s, blocks are named by `Name`s, and a model is a `ModelSpec` of specs whose closures the
runtime calls. A typed Rust model lowers into it; the binding builds one directly from the definition
(`wasm/src/spec/`, a file per kind of block, as `wasm/src/def/` reads them): an `AggregateSpec` (with a `CommandSpec` per command it lists), `ViewSpec`,
`PolicySpec`, `ProjectionSpec`, `StreamSpec`, `DecisionSpec`, `QuerySpec`, `SagaSpec`, `RewriteSpec`,
`CompactionSpec` or `OperationSpec` per block, named as the definition names it, with a source spec per
source it reads, and closures that call the block's JavaScript callbacks (`wasm/src/callbacks/`,
`wasm/src/task/`) with the definition they hold. So a model has as many blocks of each kind as it
declares. A view without `initial` keeps `null` as each key's state; a view that folds no source is not
declared (nothing reaches it).

Every event, state, rejection, reply and answer the binding gives the runtime is a `JsVal`. A command is a
`JsCommand`: its name (its `_tag`), its payload, and where it goes, which its aggregate's or decision's
`keyOf` says as it is sent (so a `keyOf` that throws rejects the step or the `fx.send`). Its tag is its
name: the runtime finds the aggregate command or the decision that decides it by name. It is written and
compared as its payload.

A callback that throws, or answers what it may not, returns a `Fault` whose payload is the binding's coded
error (`CALLBACK` or `INVALID`) and whose message is that error's description: the runtime keeps the first
fault and halts the run, and `runStory` rejects with the error. What upstream takes as a defect stays a
defect: a policy's or saga's handler that throws or rejects, a projection's handler, an archive, a query's
handler, an adapter that throws or rejects.

Each run of the model (each order a story explores) calls the definition's `build()` once as it builds its
handlers: the handle lives in the run's `Resources`, its policies, projections, queries, sagas and
compactions take it from there, and the run hands it to `release` when it ends (`Resources::on_release`). A
`build` or `release` that throws halts the run with a `CALLBACK` error.

A story's steps become a `DynScenario` (`wasm/src/steps/`, a file per family of steps), run on a `Story` configured through
`DynStory`: its stubs, its adapters and the `Upstream` dialect. Policies and sagas act through `DynEffects`.
The binding uses none of the library's typed traits: only the public `dynamic` API, which any host can use.

### 2. The value wrapper: JSON, compared as JSON, shown as upstream shows it

`JsVal` (`wasm/src/value.rs`) is the type of every event, command payload, rejection, reply and answer. It
keeps the JSON text, its two shown forms, and the `_tag`: `Clone` is cheap, `PartialEq` compares the JSON
text (upstream's `show(a) === show(b)`). `{:?}` writes upstream's `show` (redacted JSON) and `{:#?}` upstream's
`brief` (computed in `js/runtime.js`); its `Message::tag` is the `_tag`; the `Upstream` dialect picks the form each place of a report wants. Upstream compares a state or a view key partially and a call's
arguments partially: `PartialEq` stays exact and symmetric, and the partial match (upstream's algorithm,
in `js/runtime.js`) is a `Check::matching` (or the `call` step's predicate) the steps hand to the library.

### 3. Async handlers, and orders that JavaScript timing cannot change

A Rust policy is a future that pauses at each effect: `cx.send` yields its turn (`Note::Yielded`), and
the driver picks which ready task runs next; the explorer replays every order that can matter. A
JavaScript handler cannot be polled: it is a promise chain that asks for effects. In `wasm/src/task/`
(`turn.rs`), a JavaScript policy or saga is a Rust future that starts the handler with an `Fx`, then loops: take every
request from its queue, perform them together through the library's `DynEffects` (each a future polled once
per poll of the task, inside it, so the runtime sees what it touches and which task runs, and their
pauses merge as the library's `all` does), settle the promises of those that ended, repeat; and when the
handler's promise settles, end (or die).

Between two requests the handler's promise chain has not run yet: it runs only once the wasm call
returns. Left to the library as it was, the task would return `Pending` with no note, which `drive` reads
as "waiting on the outside world" (`TaskState::External`), and it would run the other ready tasks first:
another task would run in the middle of this one's turn, and how many microtasks or timers the handler
waits for would decide the order. So the library got `Note::Busy`: a task that is in the middle of its
turn and waits for its host says so (`DynEffects::hold`), becomes `TaskState::Busy`, and `drive` polls a busy
task before anything else and returns `Pending` (the story waits) while it stays busy, without asking the
scheduler anything. The task wakes the story when its handler asks for the next effect or ends. So a
JavaScript task's turns end exactly where a Rust task's would, at its effects, and the orders explored do
not depend on timing. Rust tasks never hold, so nothing changes for them.

With effects in flight the handler may be waiting on them and nothing else, and holding the turn would
stall the story. So after the handler last ran (it started, or a promise of it settled) the task holds
until the host is idle, a `setTimeout(0)` tick after everything the handler queued, and then, if it asked
for nothing more, waits on its effects in flight with the notes they paused with (`Note::merge`: a death
wins, then a yield, then a hold, then the earliest wake-up). With nothing in flight it holds, as before,
until the handler asks for something or ends.

`src/runtime/drive.rs`'s test `a_task_waiting_on_its_host_keeps_its_turn` checks this in Rust: a policy
that holds three times before and after its command explores the same two orders, with the same steps in
each, as one that does not; with `Busy` read as `External` it explores one order, with the other policy
run in the middle of its turn. The smoke test checks it from JavaScript (`wasm/smoke/races.mjs`): a policy that awaits a 5 ms timer
before and after its command still runs in both orders (with the old behaviour, built and run once to
check, it ran in one).

Real calls are the library's `External` case and stay so: an adapter's promise is awaited as a future
(`Settled`), the task waits on the outside world, and the others go on, as the library does for a Rust
adapter. So, as with Rust adapters, when two tasks wait on real calls at once, the one whose adapter
settles first goes on first: that order follows wall-clock time and is not explored. Upstream waits for
every observed call in flight before it goes on; the port's driver does not (an ad hoc check: two policies
each awaiting a real call, then writing one stream, committed `A,B` with adapter delays 0/30 ms and `B,A`
with 30/0 ms, one order each).

`Scenario::run` is an async function; `check()`'s thread-parking `block_on` cannot work on wasm. The binding
does not use `wasm-bindgen-futures`: a run (a `Driven`, as a host's `settle` and `result` are) is polled by
`drive` in `js/runtime.js`, once at the start and again on each wake (as a microtask). That keeps a panic
from leaving the story's promise pending forever: a trap out of `poll` rejects it.

### 4. What the port does not have, and panics

`defineModel` throws `NOT_PORTED` for upstream blocks the port lacks: a model's `apis`. `runStory` rejects `NOT_PORTED` for the
`Probe` and `Loose` steps and for `options.host`. Nothing unported that the binding reads passes silently;
it does not read a `quiet` field on a `Rewrite` or `Compact` step (the library's story has `quietly()`, the
binding's steps do not), so the shim refuses upstream's `quietly` itself (see the step table above). It is
upstream-internal (`@internal` in Story.ts), and only Verify uses it, through upstream's own Story.

A panic hook records the panic's message. A panic traps: out of a story's poll, `drive` rejects the story
with `code: "PANIC"` and the message; inside a call from a JavaScript callback back into the module, the
callback's caller may catch the trap, so `defineModel`, `runStory`, `createHost`, every host method and every poll check whether a panic
happened and fail with it. The module is not usable after a panic (Rust state may be half-updated): every later
call throws `PANIC`; load a fresh instance.

## Loose ends

- **Verify** (rule search) is not bound: it needs commands as `Action`s, answers per operation, and rules
  over the typed `World`.
- A handler that asks for effects at once and then awaits its own timers or I/O (not `fx`) may park on
  the effects in flight before it asks for the next one: the binding waits for the host to be idle (a
  `setTimeout(0)` tick) only while nothing of the handler is in flight.
- A handler that never asks for another effect and never settles holds the story forever (it is in the
  middle of its turn). There is no timeout. So does a handler that awaits something only another task
  can settle (a JavaScript promise shared by two policies, say): the busy task keeps its turn, and the
  other never runs. Tasks meet through the runtime (commands, state, signals), not through JavaScript.
- The order in which tasks waiting on real calls go on is the order their adapters settle (see 3 above).
- A `check` function that throws fails the step with "does not pass the check"; its error text is lost.
- Beyond the smoke test, the binding is run by upstream's Story suites through `conformance/` (see `conformance/RESULTS.md`).
- A trap straight out of a story's poll (as opposed to one in a call from a callback) has not been
  exercised: `drive`'s conversion of a `WebAssembly.RuntimeError` into a `PANIC` rejection is untested.
