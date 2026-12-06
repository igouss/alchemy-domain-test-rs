Up: [conformance/README.md](../README.md)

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

