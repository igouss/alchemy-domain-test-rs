Up: [conformance/README.md](../README.md)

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
  own prover over the Rust code (`alchemy-domain-prove`, [`prove/README.md`](../../prove/README.md)),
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
upstream test it mirrors: `cargo test -j4 --test verification upstream::` (the search, no solver, under a
second) and `cargo test -j4 -p alchemy-domain-prove --test upstream` (with z3, about half a
second). They pin the outcomes upstream's tests assert, on the Rust implementation itself
rather than through the wasm build. [`prove/README.md`](../../prove/README.md) classifies every
test of those files: mirrored, not mirrorable (about TypeScript source, the TypeScript prover,
`Schema` or JavaScript numbers), or a gap, with what porting it takes. Use them to check the
port's verify semantics where this suite needs a materialized tree and nine minutes.

Known baseline failure unrelated to the port: DecisionApi.test.ts "plain HTTP takes its input
as the body" uses `@effect/platform-bun`'s BunHttpServer, so it needs the Bun runtime
(`ReferenceError: Bun is not defined` under Node).

