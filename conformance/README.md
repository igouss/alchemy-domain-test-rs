# Conformance harness: upstream Story tests against the Rust port

Runs upstream `@alchemy.run/domain`'s own Story tests (and, opt-in, its Verify /
Explore tests) under vitest, with one switch that swaps the Story runner:

- `IMPL=upstream`: `@alchemy.run/domain/Story` is the real npm package (2.0.0-beta.88).
- `IMPL=wasm` (default): `@alchemy.run/domain/Story` is `shim/Story.ts`. Its `Story.make`
  runs every story on the wasm-compiled Rust runtime (`../wasm/pkg`), never on upstream's
  runner; the step constructors, types and `StoryFailure` are upstream's. See "How the shim
  works" below, and `RESULTS.md` for what passes, what fails and why.

Everything else (`@alchemy.run/domain`, its other subpaths, `effect`) is always the real
upstream package. The test files are read directly from the upstream checkout; nothing is
copied into this repo.

## Install

```sh
cd conformance
npm install        # exact versions; effect is pinned to 4.2.0 via overrides, as upstream does
```

Versions come from the upstream monorepo (`pnpm-workspace.yaml` catalog/overrides and
`pnpm-lock.yaml`): effect 4.2.0, @effect/vitest 4.2.0, @effect/platform-node 4.2.0,
vitest 5.0.4; @alchemy.run/domain, @alchemy.run/test, @alchemy.run/effect-cluster and
alchemy 2.0.0-beta.88 (alchemy is a required peer of the domain package; the
`DurableObjects`/`EffectCluster` subpaths and `sim-host.ts` import it); foldkit 0.170.0
(`@alchemy.run/domain/Foldkit`, used by Query.test.ts).

## Build the wasm runtime

The shim loads `../wasm/pkg/alchemy_domain_test_wasm.js`. Build it (needs the
`wasm32-unknown-unknown` target and `wasm-bindgen-cli`; see `../wasm/README.md`) after any
change under `../src` or `../wasm/src`:

```sh
npm run build:wasm                   # runs ../wasm/build.sh: cargo build --release + wasm-bindgen into ../wasm/pkg
```

`report:wasm` builds first, so a report never runs a stale `pkg`.

## Run

```sh
npm run report:wasm                  # build the wasm, then IMPL=wasm SUITE=story
npm run report                       # IMPL=wasm (default), SUITE=story (default), no build
IMPL=upstream npm run report         # baseline against the unmodified upstream runner
IMPL=upstream npm test               # plain vitest output instead of the table
npm run report -- --project integration-domain   # extra args go to vitest
npm run report -- -t "anyOrder"                  # filter by test name
```

`npm run report` (scripts/report.mjs) runs vitest with the JSON reporter, prints a per-file
table of passed / failed / skipped (a file that does not load shows `LOAD ERROR`) and the
failing tests with the first line of each failure, and writes
`results/<IMPL>-<SUITE>[-<ref>].{json,log,md}` (gitignored), plus, under IMPL=wasm,
`results/wasm-<SUITE>.trace.jsonl`: one line per story the shim ran (see "Trace"). It exits 0 when the run
completed, whatever the outcome, and 2 when vitest produced no JSON.

The shim, the stand-ins and the seam test type-check with TypeScript (not a dependency of the rig; vitest
strips types without checking them), once `../wasm/pkg` is built, since the shim reads the binding's
declarations:

```sh
npx -p typescript@5.9.3 tsc --noEmit -p .   # from conformance/; tsconfig.json maps @upstream/domain/Story for tsc
```

Environment:

| variable | default | meaning |
| --- | --- | --- |
| `IMPL` | `wasm` | `wasm`: Story resolves to shim/Story.ts. `upstream`: the npm package. |
| `SUITE` | `story` | `story`, `verify` (slow, see below) or `all`. |
| `ALCHEMY_REPO` | `/home/elendal/Projects/github/alchemy` | upstream checkout the tests are read from (read-only). |
| `CONFORMANCE_TRACE` | set by report.mjs | file the shim appends one JSON line per story to. |
| `CONFORMANCE_SEAM_LOG` | unset | `1`: the shim prints one line per story to stderr (outcome and test). |

### Version skew and `npm run upstream:tag`

The checkout's HEAD is ahead of the npm release (`git describe`:
`v2.0.0-beta.88-72-g...`). Of the files run here, only `Query.test.ts` changed since the tag
(three `Story.query` steps for a `take` fix that is not in the release), so its test
"pages by cursor, and clamps take to the declared maximum" fails against beta.88 when run
from HEAD. To run the tests as released:

```sh
npm run upstream:tag                 # git archive v2.0.0-beta.88 -> .upstream/v2.0.0-beta.88 (gitignored)
ALCHEMY_REPO=$PWD/.upstream/v2.0.0-beta.88 IMPL=upstream npm run report
```

`git archive` only reads the clone. The materialized tree sits under this project, so
Node's and upstream's own module resolution find this project's node_modules from it.
The verify suite needs that (next section).

## What runs

`suites.mjs` lists every file, its vitest project and timeout, and every exclusion with
its reason.

**SUITE=story** (default, about 10 s):

- `packages/integration-tests/test/Domain/`: Story, StoryOrder, Saga, Schedule, Books, Key,
  Projection, Query, Telemetry, Rewrite, Vault, DecisionApi (timeout 120 s, upstream's
  runner default).
- `examples/cloudflare-domain/packages/domain/test/`: Bank.story, Address;
  `examples/cluster-domain/packages/domain/test/Bank.story`.
- `seam/seam.test.ts`: checks the switch itself.

**SUITE=verify** (opt-in, about 9 minutes; Bank.explore alone takes about 8): the
`packages/domain/test` files that use Story with Verify/Explore/Prove (Histories, Verify,
Walks, Relation, Decision, Time, Sealed, Assure), the ones that use Verify/Explore without
Story (Eventually, Guards, Faults, Nodes, Reading, Syntax, Waiting, Transitions), and the
example's Bank.verify, Bank.explore and Consumer. They need z3 (the `z3-solver` dependency
of the domain package) and upstream's source prover. **Run them only from a materialized
tree** (`npm run upstream:tag`). Upstream's prover reads a model's source and resolves its
imports by walking up to the nearest `node_modules` (`src/Prove/internal/Resolve.ts`). The
clone has none, so run from the clone those tests fail for reasons that have nothing to do
with the code under test. Reading.test.ts also needs the `@domain-test/rules` workspace
package, which `upstream:tag` links in.

**Not run** (see `excluded` in suites.mjs):

- TutorialBank.test.ts, examples/cloudflare-domain/packages/web/test/Bank.test.ts and
  examples/cloudflare-domain-better-auth/test/Notes.app.test.ts: their `Story` is
  `effect/ui/testing` (a UI story), not the domain Story.
- examples/cloudflare-ai-issues/test/Board.verify.test.ts: needs `@alchemy.run/ai` and that
  example's AI/Cloudflare wiring.
- Bank.prove.test.ts, packages/domain/test/Page.test.ts and the prover-internal tests
  (Conformance.\*, Dual.\*, Misuse.\*, Interpreter, Known, Library, ...): Prove only, on
  upstream's prover, which reads TypeScript source. The port proves an aggregate's rules with its
  own prover over the Rust code (`alchemy-domain-prove`, [`prove/README.md`](../prove/README.md)),
  which these tests cannot reach.
- packages/domain/test/types/*.ts: compile-time type assertions, no runtime tests.
- The other integration-tests/Domain files: they do not use Story.

Verify-suite baseline (IMPL=upstream, from `.upstream/v2.0.0-beta.88`): 98 passed and 10 failed,
in Histories (3), Decision (1), Nodes (1), Verify (1), Bank.explore (3) and Bank.verify (1).
The failures are all about what the prover read or proved (`checked` where `proved` was
expected, "does not declare the decision", "the explorer could not read Bank.model.ts:106").
They are **not diagnosed**. One untested guess: the prover reads the published `lib/*.js`
(Node conditions), while upstream's own CI resolves `@alchemy.run/domain` to the workspace's
`src/*.ts`. Compare IMPL=wasm verify results against this baseline, not against all-green.

**An equivalent confidence check, without vitest.** The semantic tests of Verify, Transitions,
Eventually, Guards, Walks, Time and Relation are mirrored as native Rust tests, each naming the
upstream test it mirrors: `cargo test -j4 --test upstream` (the search, no solver, under a
second) and `cargo test -j4 -p alchemy-domain-prove --test upstream` (with z3, about half a
second). They pin the outcomes upstream's tests assert, on the Rust implementation itself
rather than through the wasm build. [`prove/README.md`](../prove/README.md) classifies every
test of those files: mirrored, not mirrorable (about TypeScript source, the TypeScript prover,
`Schema` or JavaScript numbers), or a gap, with what porting it takes. Use them to check the
port's verify semantics where this suite needs a materialized tree and nine minutes.

Known baseline failure unrelated to the port: DecisionApi.test.ts "plain HTTP takes its input
as the body" uses `@effect/platform-bun`'s BunHttpServer, so it needs the Bun runtime
(`ReferenceError: Bun is not defined` under Node).

## How it is wired

- **`@alchemy.run/test`** (what the integration tests import) is on npm, but its `describe`/`it`
  register into its own registry for its Bun runner (`alchemy-test`); under vitest they would
  collect nothing. `stand-ins/alchemy-test.ts` keeps its surface on top of vitest:
  `expect`/`assert` are the real ones from `@alchemy.run/test/Expect`; `it.effect` (scoped,
  TestClock + TestConsole) and `it.live` (scoped) are `@effect/vitest`'s, which upstream's
  Api.ts says it matches; a plain `it` whose body returns an Effect fails as upstream's does;
  `{ tags }` and `exclusive` are dropped (they only select and schedule tests in upstream's
  runner); `optInTags` skips (upstream skips them unless a --tags filter names them; none of
  the included files use it). Upstream's runner retries a failing test twice by default; here
  `retry` is 0, so flaky outcomes stay visible.
- **vitest.config.ts** has one vite plugin (`conformance-seam`):
  - `@alchemy.run/domain/Story` goes to `shim/Story.ts` when IMPL=wasm. Only that exact
    specifier; `@alchemy.run/domain` and its other subpaths are untouched.
  - `@upstream/domain/Story` always goes to the real `node_modules/@alchemy.run/domain/lib/Story.js`,
    so the shim can build on it without importing itself.
  - `@alchemy.run/test` goes to the stand-in.
  - A bare import from a file outside this project (the upstream checkout has no
    node_modules) resolves as if it were imported from here.
- **setup/node-resolve.ts** registers the same rules as a Node module hook
  (`module.registerHooks`), because upstream's Verify/Prove/Explore load model files with a
  native `import()` that bypasses vite. Its bare-import rule is what the verify suite needs
  when run from the clone. Its Story rule is there for completeness and does not fire today: no
  model or fixture file (only test files) imports `@alchemy.run/domain/Story`.
- **tsconfig.json**: vite transforms every file with this one. Upstream's own tsconfigs
  reference projects that a partial checkout does not have.
- `fsModuleCache: false`: vitest 5 persists transformed modules, with their resolved imports,
  across runs. That cache is not keyed on IMPL, so switching IMPL would silently keep the
  previous mode's Story.

### What the alias does not catch

The main entry `@alchemy.run/domain` does not export Story (`index.ts` only points to the
subpath in a comment). Inside the package, Story is imported **relatively**:

- `lib/Verify.js`: `import { Story } from "./Story.js"`
- `lib/Verify/internal/Histories.js`: `import { loose, probe, quietly, Story } from "../../Story.js"`

No other module of the package imports Story. The node_modules package is loaded natively,
not through vite, so these imports always get upstream's Story. With IMPL=wasm,
Verify/Explore tests therefore mix two runners: the test builds its `Story.make(...)` with
the shim, and Verify runs histories with upstream's Story internals (`probe`, `loose`,
`quietly`). Read verify-suite results under IMPL=wasm as mixed, not as a verdict on the port.
`quietly` is upstream-internal (`@internal`, used only by Verify): the shim refuses it in a story
(`not ported: Story.quietly ...`), as the binding's `Rewrite` and `Compact` steps take no `quiet`.

### Tests that drive a model through clients

Tests that build a model on a platform (`@alchemy.run/domain/InMemory`, Durable Objects, Effect Cluster)
and drive it through its clients never call `Story.make`, so the alias does not reach them: they run on
upstream under either IMPL. The binding has the port's host (`createHost`, `../wasm/README.md`), but the
rig does not route these tests to it: the only seam is aliasing `@alchemy.run/domain/InMemory`, which
would move every test that uses InMemory at once, and upstream's `Platform` contract (the stores and
Kernel kits it hands a platform) is not what the port's host is. `RESULTS.md` ("Tests that never reached
the runner") has the census of those tests and what such a switch would need.

### Proving the seam

`seam/seam.test.ts` runs in every suite:

- Under IMPL=wasm the module the tests get exports `conformanceShim === "wasm"`; under
  IMPL=upstream it has no marker, and its `Story` is the very object the real `lib/Story.js`
  (the one Verify imports) exports. The main entry has no `Story` in either mode.
- Under IMPL=wasm a one-aggregate story goes through the shim's `Story.make`: a passing story
  increments `wasmRuns.finished`, and a deliberately wrong `then` fails with the Rust
  library's report, in the binding's upstream dialect (`expected [{"_tag":"Incremented",...}]`,
  the step list's `expected Incremented { by: 3, total: 6 }`, the Rust report's "events so far").
  The IMPL=upstream twin checks upstream's own wording. What tells the runners apart is the
  `wasmRuns` counter, not the wording.
- `CONFORMANCE_SEAM_LOG=1 IMPL=wasm npx vitest run --project integration-domain StoryOrder`
  prints `[conformance] wasm story passed|failed|not-ported (<test>)` for every story.

## How the shim works

`Story.make(Model, { layer, stub })` returns `(...steps) => Effect`. `shim/Story.ts` is the entry the
tests import and holds `make` (2 and 6); the rest is under `shim/story/`, one concern per module:
`model.ts` (1), `run.ts` (one story on the runtime), `session.ts` (what a run's parts share), `host/` (the services of
3, by kind), `layer.ts` (the per-run build of the story's Layer), `blocks/` (4, by kind of block),
`steps.ts` (5), `values.ts` (codecs and handles), `telemetry.ts` (7), `trace.ts`, `notPorted.ts`, `fx.ts` and `wasm.ts`.
Each call:

1. **Reads the model once** (`analyse`): the codecs (`Schema.toCodecJson`, as upstream's kernel
   stores values), which aggregate takes which command, and the blocks the port lacks: views
   of a source outside the model (and policies and projections on a dropped view). A decision's command is routed to the decision: its `keyOf`, `decide`
   (with each instance's `record` made by upstream's `Decision.recorded`, so a recorded event
   names its stream) and `reply` run as user code. Every command passes the events and rejections
   it declares, by tag, and the library judges each decision against them (upstream's `judge`).
2. **Refuses what the port lacks.** A model with any such block is refused: the story dies
   `not ported: the model has blocks the port lacks: ...` before the runtime is called. There is
   no mode that drops such blocks and runs the rest.

3. **Builds the story's Layer** on services the shim implements over the wasm `Fx` of the
   task that runs: aggregate clients (`send`, `schedule`, `get`), decision clients (`send`),
   view hosts (`get`),
   external systems (stubbed ones through `fx.call`; real ones, which the test provides around
   the story, become the binding's adapters), saga clients (`start`), stream hosts (`append` and
   `rewrite`, in either handler, for the input it is handling: each input handed to a handler has a
   sink, and a write with anything else dies with upstream's `ForeignAppend`), and a
   `WorkflowEngine` whose activities run inline and whose waits are the runtime's
   (`fx.wait` for a `DurableDeferred`, `fx.sleep` for a `DurableClock` and for `Effect.sleep`).
   The policies' and projections' handlers and the sagas' workflows come out of that Layer, as
   upstream builds them, and become the binding's `react`, `project` and `run` callbacks. A
   projection's handler gets one input at a time and runs with `runInstantly` (an asynchronous
   one is not ported); what it wrote goes back to the runtime, in order, which checks its `writes`.
4. **Translates the model** to `defineModel`: `decide`/`evolve`/`reply`/`keyOf` call the
   upstream functions on decoded values and encode what they return. An effectful `decide`
   runs with `runInstantly` and the services the story's `provide` steps give.
5. **Translates the steps** to the binding's plain objects (events, commands, rejections and
   replies encoded by their own schemas; `anyOrder`/`inOrder` to `wasm.anyOrder`/`inOrder`;
   a plain-JSON partial state to `partial`, anything else to a `check` that runs upstream's
   partial match; `Story.emitted` to an `Emitted` step; `Story.streamed` to a `Streamed` step with its entries
   encoded; `Story.query` to a `Query` step, its input encoded by the query's `input` fields
   and its answer checked as plain JSON (`rows`, `partial`) or decoded by the query's wire
   schema for a `check`. A query's handler runs with `runInstantly` under the story's provided
   services, and reads views and aggregates (`get`) from what the binding hands it; `Story.died` to `Returned` with
   `{_tag: "Died"}`; `Story.advance`'s duration to milliseconds, or as given when it is not
   one) and calls `runStory`. Codecs mark upstream's `Redacted` values `{"~redacted": json}`,
   so the runtime compares them by value and prints `<redacted>`. Views are translated with
   their `from` (aggregates and views), `initial` (only for a stateful view), `events`, and
   `keyOf`/`evolve`/`emit` wrapped to decode and encode around upstream's own functions.
   Policies and projections give their `keyOf` the same way: which function an event goes to
   (by tag, then by source name, else the source's id) and its routes are the binding's, as
   upstream's `keyRoute` picks them. Aggregates give their `events`: the binding fails the
   story when an instance records any other.
6. **Maps the outcome**: `{ok: true}` succeeds; a failure becomes upstream's `StoryFailure`
   with the Rust report's `step`, `reason`, `message`, `steps`, `events` and `order`,
   word for word. The Rust report reads as upstream's where it can because the binding gives
   the library an upstream `Dialect`, never because the shim rewrites it. `NOT_PORTED` from the binding, or any "not ported" feature met in any
   explored order (even one a handler caught), makes the story die `not ported: <feature>`.
7. **Forwards the runtime's telemetry** (`story/telemetry.ts`). `runStory` gets a `tracer` (when the
   story fiber traces: `References.TracerEnabled`) and a `meter`. Each span the Rust runtime starts
   becomes a span of the story fiber's tracer (`Effect.tracer`), made with `tracer.span`: its name,
   kind, attributes, links and outcome as the runtime gives them, its parent (and each link's span) the
   span object the runtime named by that id: one it started in this story, the span the story fiber
   runs in (passed as `parentSpan`, so a story's sends continue the test's span as upstream's do), or a
   handler's own span registered as the handler asked for an effect in it; times are the story's
   clock in nanoseconds; it ends with an `Exit` (success, a failure, a defect, or an interruption for
   what was still open when the run ended). The handler's Effect runs with the runtime's span as its
   current span (`Effect.withParentSpan`, given the span the binding hands it: `cx.span` to `decide`
   and a query, `fx.span` to a policy), so `Effect.annotateCurrentSpan` lands on the engine's span, as
   upstream's does. A handler that opens a span of its own around a client's call (`Effect.withSpan`)
   makes its requests through `fx.within` with that span (registered with the story's telemetry, so the
   runtime's span is that span object's child), so what it sends continues that span. Each metric update
   goes to upstream's metric of that name, found among `Domain.Telemetry`'s exports by its id, with
   `Metric.update(Metric.withAttributes(metric, attributes), value)` in the story fiber's context, so
   `Metric.value` in the test body sees it. The shim invents no span, attribute or metric. Upstream
   instruments a saga run and a real external system's calls inside their Layers (`observeRun`,
   `observeOps`), which the shim runs: it declares its sagas `observesRuns` and its adapters
   `observesCalls`, so the runtime records neither and hands over what those Layers trace with: a run's
   `cause`, which goes into its payload as upstream's `__cause` (blocks/sagas.ts), and the span of the
   task making a call, which the adapter's call runs in (host/externals.ts).

What the shim cannot express dies `not ported: <feature>` (for example a projection handler that
waits on something asynchronous, a stream read outside a story step). A view read `atLeast` a write is a plain read: the
Rust runtime folds views when events commit, so a write with a receipt is already in them. There is no
fallback to upstream's runner and nothing keyed on test names.

The helpers `decidedAt`, `settle`, `rejectionTag`, `runInstantly` and `targetId` (from
`@alchemy.run/domain/internal`) and `ExternalSystemSchemaError` are imported by path from
`node_modules/@alchemy.run/domain/lib`, because the package's exports map hides them.

The story's Layer is built per run, as upstream builds it per explored order: the shim hands
`defineModel` a `build` that builds the Layer (on a workflow engine of the run's own, which its
sagas register with) and a `release` that closes its scope, and the binding calls them once
per order the Rust runtime explores, passing each handler callback its run's build. A Layer
that builds asynchronously is not ported (a run's handlers are built inside the runtime's
synchronous step). What upstream reads from a build as it builds the model (whether a
projection's implementation has a `rewrite` handler, a query's `take`) the binding reads
from each run's build too: a projection's `followsRewrites(run)` and a paged query's
`take(run)` look them up in that run's Layer, so the shim never builds a Layer outside a run.

### Trace

With `CONFORMANCE_TRACE=<file>` (report.mjs sets it), every story appends a JSON line:
`file`, `test`, `outcome` (`passed`, `failed`, `not-ported` or `error`), `ranWasm` (the
Rust runtime ran it), `removed` (the model's blocks the port lacks), `stepFeatures` (not
ported features the steps use), `detail`, `order` (for a failure) and
`overlappingRequests` (requests a handler made while another of its requests was in flight;
the binding performs them together). A passing test with no line where `ranWasm` is true
never touched the runner. `RESULTS.md` was written from these files and the JSON reports; its (b)/(c)/(d)/(e)
classification was assigned by hand (it says which), there is no script that regenerates it.

## Test files and the shim

`shim/Story.ts` exports what the tests import from `@alchemy.run/domain/Story`: `Story`
(upstream's step constructors with `make` replaced) and upstream's types and `StoryFailure`
(`export *`). Some test files destructure the steps (`const { given, when, then } = Story`).
