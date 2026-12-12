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
change under `../src` (the binding is `../src/wasm`):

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
completed, whatever the outcome, and 2 when vitest produced no JSON. `node scripts/count-wasm.mjs results` prints
the wasm run's counts as one line of JSON, which `cargo xtask gates full` compares with `xtask/expected.toml`;
with `--cases` it prints each case of the run and whether it passed on the wasm runtime, which the gate's
`traced` check holds against [`upstream.toml`](upstream.toml) and [`traced/`](traced/) (see
[What runs](docs/what-runs.md)).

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

## Contents

- [What runs](docs/what-runs.md)
- [How it is wired](docs/how-it-is-wired.md)
- [How the shim works](docs/how-the-shim-works.md)
- [Test files and the shim](docs/test-files-and-the-shim.md)
