Up: [wasm/docs/the-api.md](../the-api.md)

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
    reply: { Increment: (state, command, events) => ({ total: state.total }) },   // optional; or one function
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
    project: (inputs, run) => inputs.map(() => [{ stream: "Card", event: { _tag: "Total" } }]),  // what it appends for each input
    rewrite: (rewritten, run) => rewritten.map(() => [{ stream: "Card", events: [] }]),  // optional: follows a rewrite of its inputs
    followsRewrites: (run) => true,                // optional, with rewrite: whether this run follows rewrites (default: every run)
    batch: (run) => 100,                           // optional: the most inputs of one key a call is handed in this run (default 1)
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

The binding checks a definition's shape; every other check is the library's, the one a typed model gets, so a
model it refuses throws `INVALID` with its `DefinitionError`, one line per problem, in upstream's words. Nothing
waits: every read is caught up as soon as a command returns, so `waitsFor` is checked and changes no answer.
