Up: [conformance/README.md](../README.md)

## What runs

`suites.mjs` lists every file each suite runs, with its vitest project and timeout.

**SUITE=story** (default, about 10 s): upstream's Story integration tests (`packages/integration-tests/test/Domain/`),
the Story tests of the Cloudflare and Cluster bank examples, and `seam/seam.test.ts`, which checks the switch itself.

**SUITE=verify** (opt-in, about 9 minutes, 8 of them Bank.explore): the `packages/domain/test` files that use Verify,
Explore or Prove, and the example's Bank.verify, Bank.explore and Consumer. They need z3 and upstream's source
prover, which reads a model's source and resolves its imports by walking up to the nearest `node_modules`
(`src/Prove/internal/Resolve.ts`). The clone has none, so **run them only from a materialized tree**
(`npm run upstream:tag`), which also links the `@domain-test/rules` workspace package Reading.test.ts needs. Under
IMPL=wasm these tests mix two runners: the test's `Story.make` is the shim's, and Verify runs histories with
upstream's Story internals ([How it is wired](how-it-is-wired.md)). Read their results as mixed, not as a verdict on
the port.

The verify suite's baseline (IMPL=upstream, from `.upstream/v2.0.0-beta.88`) is 98 passed and 10 failed, in
Histories (3), Decision (1), Nodes (1), Verify (1), Bank.explore (3) and Bank.verify (1), all about what the prover
read or proved. They are not diagnosed; one untested guess is that the prover reads the published `lib/*.js` where
upstream's CI resolves the workspace's `src/*.ts`. Compare IMPL=wasm verify results against this baseline, not
against all-green. The port's own check of the same cases needs no vitest: upstream's Verify tests are mirrored as
Rust tests, `cargo test -j4 --test verification upstream::` (the search) and
`cargo test -j4 --features prove --test upstream` (with z3), each named in `../traced/domain/`.

**Not run**: every other upstream test. [`../upstream.toml`](../upstream.toml) says which upstream files are in scope
and which are not ported whole, and the tables of [`../traced/`](../traced/), one per upstream file, trace each other
case that does not pass on the wasm runtime to the Rust tests that pin it, to what is not ported, or both.
`cargo xtask gates full` holds every case to one of those ([xtask/traced.md](../../xtask/traced.md)).

DecisionApi.test.ts's "plain HTTP takes its input as the body" fails under either IMPL: it needs the Bun runtime.
