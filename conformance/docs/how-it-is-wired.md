Up: [conformance/README.md](../README.md)

## How it is wired

- **`@alchemy.run/test`**, which the integration tests import, registers `describe` and `it` into its own registry
  for its Bun runner, so under vitest they would collect nothing. `stand-ins/alchemy-test.ts` keeps its surface on
  vitest: `expect` and `assert` are its own, `it.effect` and `it.live` are `@effect/vitest`'s (which upstream's
  Api.ts says it matches), and `tags` and `exclusive`, which only select and schedule tests, are dropped. Upstream's
  runner retries a failing test twice; here nothing is retried, so a flaky outcome stays visible.
- **vitest.config.ts** has one vite plugin, `conformance-seam`. Under IMPL=wasm it sends exactly
  `@alchemy.run/domain/Story` to `shim/Story.ts`; `@upstream/domain/Story` always goes to the real `lib/Story.js`,
  so the shim can build on it without importing itself; `@alchemy.run/test` goes to the stand-in; and a bare import
  from the upstream checkout, which has no `node_modules`, resolves as if from here. `fsModuleCache` is off: vitest
  keeps transformed modules across runs, keyed without IMPL, so switching IMPL would keep the previous mode's Story.
- **setup/node-resolve.ts** registers the same rules as a Node module hook, because upstream's Verify, Prove and
  Explore load model files with a native `import()` that bypasses vite.
- **tsconfig.json** is the one vite transforms every file with: upstream's own reference projects a partial
  checkout does not have.

### What the alias does not catch

Inside the package, Story is imported relatively, by `lib/Verify.js` and `lib/Verify/internal/Histories.js`, and
the package is loaded natively, not through vite, so those imports always get upstream's Story. Under IMPL=wasm a
Verify or Explore test builds its `Story.make(...)` with the shim while Verify runs histories with upstream's
`probe`, `loose` and `quietly`.

Tests that build a model on a platform (`@alchemy.run/domain/InMemory`, Durable Objects, Effect Cluster) and drive
it through its clients never call `Story.make`, so they run on upstream under either IMPL. The binding has the
port's host (`createHost`), but the only seam would be aliasing `@alchemy.run/domain/InMemory`, which moves every
test that uses it at once, and upstream's `Platform` contract (the stores and kernel kits it hands a platform) is
not what the port's host is. RESULTS.md's "Tests that never reached the runner" counts them.

### Proving the seam

`seam/seam.test.ts` runs in every suite. Under IMPL=wasm the Story module exports `conformanceShim === "wasm"`, a
story through it increments `wasmRuns.finished`, and a deliberately wrong `then` fails with the Rust library's
report in the upstream dialect; under IMPL=upstream the module is the very object `lib/Story.js` exports, and the
twin checks upstream's wording. What tells the runners apart is the `wasmRuns` counter, not the wording.
`CONFORMANCE_SEAM_LOG=1` prints `[conformance] wasm story passed|failed|not-ported (<test>)` for every story.
