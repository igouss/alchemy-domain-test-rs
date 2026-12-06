# Conformance results: upstream Story tests on the wasm Rust runtime

These numbers come from runs made on 2026-12-06 (the last after all of this session's work: see "What changed since the previous results"), with this tree's `wasm/pkg` built from the current sources (`../wasm/build.sh`, what `npm run build:wasm` runs), then `IMPL=wasm node scripts/report.mjs --maxWorkers=2`:

```sh
cd conformance
npm run report:wasm -- --maxWorkers=2     # results/wasm-story.{json,md,trace.jsonl}
IMPL=upstream npm run report              # baseline: results/upstream-story.{json,md}
```

- Upstream: `@alchemy.run/domain` 2.0.0-beta.88 from npm. The tests are read from the checkout at `ALCHEMY_REPO` (HEAD, not the tag).
- Only SUITE=story was run. **The verify suite was not run under IMPL=wasm.**
- Baseline (IMPL=upstream, from an earlier run on the same day; not re-run for this update): 250 passed, 2 failed, 1 skipped. The two failures are:
  - DecisionApi "plain HTTP takes its input as the body": `Bun is not defined` under Node.
  - Query "pages by cursor, and clamps take to the declared maximum": version skew between the HEAD test and the beta.88 package; see README. It passes on wasm.
- **250 passed** (153 ran on wasm, 97 never reached it), 1 failed, 2 skipped. The binding's new host (`createHost`) changes none of this: the rig does not route the 97 to it (see "Tests that never reached the runner"). No model or story in these suites has anything the shim refuses (no trace entry has `removed`, and none is not ported).
- The one failure is unrelated to the port (Bun).
- The seam suite: `IMPL=upstream` 5 passed, 1 skipped; `IMPL=wasm` 4 passed, 2 skipped.

## Contents

- [Where the logic runs, per block kind](docs/results/where-the-logic-runs.md)
- [Routing decisions (stage 3c)](docs/results/routing-decisions.md)
- [How the tests were counted](docs/results/how-the-tests-were-counted.md)
- [Per file (a model with any block the port lacks is refused)](docs/results/per-file.md)
- [What changed since the previous results](docs/results/what-changed-since-the-previous-results.md)
- [Porting backlog](docs/results/porting-backlog.md)
- [(c) Behavioural divergences](docs/results/c-behavioural-divergences.md)
- [(d) Limits of the binding or the shim](docs/results/d-limits-of-the-binding-or-the-shim.md)
- [(b) Wording: upstream says X / Rust says Y](docs/results/b-wording.md)
- [(e) Unrelated to Story](docs/results/e-unrelated-to-story.md)
- [Tests that never reached the runner](docs/results/tests-that-never-reached-the-runner.md)
- [Every failing test](docs/results/every-failing-test.md)
