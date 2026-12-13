Up: [The API](../the-api.md). Continues [`defineModel(definition)`](define-model.md).

### The callbacks

`keyOf`, `decide`, `evolve`, `reply`, a view's `keyOf`, `evolve` and `emit`, and `reactsTo` are synchronous and
pure: they run inside the runtime's commit, and must not call `fx`. If one throws, or answers what it may not, the
run rejects with that error (`CALLBACK` or `INVALID`) and nothing it did after counts. The others are a policy's,
a projection's, a query's or a saga's: what they throw or reject with is a defect, as upstream's is, and the story
fails with it.

| Callback | Called | Arguments | Answers |
| --- | --- | --- | --- |
| `keyOf(command)` | each time a command is routed | the command | its instance's id |
| `decide` | for each command sent | `(state, command, cx)`, `cx = { now, commandId, version, services, span }` | an **array** of events, or anything else but `undefined`/`null`: the rejection. A tag a command listed as `{ name, events, rejects }` does not declare fails what sent it, and nothing commits (upstream's `UndeclaredDecision`) |
| `evolve` | for each event recorded, history included | `(state, event, envelope)`, `envelope = { id, stream, seq, at, commandId, correlationId }` | the next state |
| `reply` | after a command is accepted | `(state after, command, events)` | the reply |
| view `keyOf` | for each event of a source the view consumes | `(event, source, state, envelope)`, `source = { aggregate \| view, id }` | a key, `{ key, route }`, or an array of them |
| view `evolve` | for each key and route the event goes to, when the view has an `initial` | `(state, event, cx)`, `cx = { key, route, source, state, envelope, at }` | the key's next state |
| view `emit` | after `evolve`, for each key and route | `(event, cx)`, `cx` as `evolve`'s with `before` and `after` | an event, an array of them, or nothing |
| `reactsTo` | for each event of `from` that passes `on` | `(event)` | truthy to react |
| policy and projection `keyOf` | for each event they consume | as a view's | as a view's; without it, the source's id |
| `react` | for each event it reacts to, once committed, as a task of the runtime | `(trigger, fx, run)`, `trigger = { aggregate \| view, id, key, route, event, state, envelope }` | a promise, or a value |
| `project` | as events commit, once per batch of a key's inputs, an input for each route an event goes to | `(inputs, run)`, each `{ key, route, source, event, state, envelope, position }` | nothing, or for each input its writes to the input's key, in order: `{ stream, event }` appends, `{ stream, events }` replaces what it appended for the input |
| projection `rewrite` | once per batch of inputs a rewrite changed or removed, in order per key, after views are rebuilt | `(rewritten, run)`, each as `project`'s input with `before` and `after` for `event` | writes, as `project`'s |
| projection `followsRewrites` | once per run | `(run)` | whether this run follows rewrites |
| projection `batch` | once per run | `(run)` | the most inputs of one key a call is handed, rounded down and at least 1 (default 1). A batch is handed over full, or as the story step or host commit that gave it ends: nothing waits for one to fill, as upstream's Story platform ignores `wait` |
| aggregate `invariants` | when a rewrite has refolded an instance | `(state)` | truthy when it holds |
| rewrite `events` | for each stored event whose `_tag` is in `changes` | `(event, input, envelope)` | the event to store, or `null` to remove it |
| compaction `rollup` | when an instance compacts | `(state, { id, version })` | the roll-up's events, which must fold back to the state |
| compaction `archive` | before the replaced events are removed | `({ id, stream, events: [{ event, envelope }] }, run)` | nothing |
| decision `keyOf` | each time its command is routed | the command | an id, or an array of ids, under each name in `reads` |
| decision `decide` | when its command is sent | `(reads, command, cx)`, each read `{ id, stream, state, version }` | an array of `{ stream, event }`, or a rejection |
| decision `reply` | after its events commit | `(states, events)` | the reply |
| query `take` | once per run of a paged query | `(run)` | `{ default, max }`, or `undefined` for upstream's 50 and 500 |
| query `handle` | for each query asked | `(input, page, cx, run)`, `cx = { now, services, views, states, open, span }` | `{ ok: true, value }` (a page: `{ entries, cursor }`), or `{ ok: false, error }` |
| saga `run` | when a run starts | `(key, input, fx, run, cause)`, `cause = { correlationId, trace? }` | a promise of `{ ok: true, value }` or `{ ok: false, error }`; `return fx.interrupted()` ends it interrupted |
| `build` | once per run of the model | `()` | what the run's handlers hold, given to each as `run` |
| `release` | once a run that built ends | `(run)` | nothing |
| adapter | for each call to an operation that is not stubbed | `(args)` | a promise of `{ ok: true, value }` or `{ ok: false, error }` |

A callback given as an object of functions is looked up by the event's or command's `_tag`, and a view's handler
then by the source's name, with a case that may itself be an object by route, as upstream's are. A model
runs as many times as a story explores orders, and `build` gives each run handlers of its own, as upstream builds a
story's Layer per order: no run sees what another wrote.

Once a saga run is interrupted, the wait it is in, or its next one, rejects `INTERRUPTED`: it stops there, undoes
what it did (upstream's compensations), and ends with `fx.interrupted()`.
