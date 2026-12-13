# Conformance harness: upstream Story tests against the Rust port

Runs upstream `@alchemy.run/domain`'s own Story tests (and, opt-in, its Verify and Explore tests) under vitest,
with one switch that swaps the Story runner:

- `IMPL=wasm` (default): `@alchemy.run/domain/Story` is `shim/Story.ts`, whose `Story.make` runs every story on
  the wasm-compiled Rust runtime (`../wasm/pkg`), never on upstream's runner. The step constructors, types and
  `StoryFailure` are upstream's.
- `IMPL=upstream`: `@alchemy.run/domain/Story` is the real npm package (2.0.0-beta.88), the baseline.

Everything else (`@alchemy.run/domain`, its other subpaths, `effect`) is always the real upstream package. The test
files are read from the upstream checkout; nothing is copied into this repo. [RESULTS.md](RESULTS.md) says what
passes, what fails and why.

## Install, build, run

```sh
cd conformance
npm install                          # exact versions, those of the upstream monorepo; effect pinned to 4.2.0 as upstream does
npm run build:wasm                   # ../wasm/build.sh, after any change under ../src (see ../wasm/README.md)
npm run report:wasm                  # build the wasm, then IMPL=wasm SUITE=story
npm run report                       # IMPL=wasm (default), SUITE=story (default), no build
IMPL=upstream npm run report         # the baseline, on upstream's runner
npm run report -- -t "anyOrder"      # extra args go to vitest
```

`npm run report` prints a per-file table of passed, failed and skipped, and the failing tests with the first line
of each failure, and writes `results/` (gitignored). It exits 0 when the run completed, whatever the outcome.
`node scripts/count-wasm.mjs results` prints the wasm run's counts, which `cargo xtask gates full` compares with
`xtask/expected.toml`; with `--cases` it prints each case and whether it passed, which the gate's `traced` check
holds against [`upstream.toml`](upstream.toml) and [`traced/`](traced/) (see [What runs](docs/what-runs.md)).

The shim, the stand-ins and the seam test type-check, once `../wasm/pkg` is built, with
`npx -p typescript@5.9.3 tsc --noEmit -p .` (TypeScript is not a dependency: vitest strips types without checking).

| variable | default | meaning |
| --- | --- | --- |
| `IMPL` | `wasm` | `wasm`: Story resolves to shim/Story.ts. `upstream`: the npm package. |
| `SUITE` | `story` | `story`, `verify` (slow, see [What runs](docs/what-runs.md)) or `all`. |
| `ALCHEMY_REPO` | none: required | upstream checkout the tests are read from (read-only), at the commit [`upstream.toml`](upstream.toml) names; `npm run upstream:tag` archives from it. |
| `CONFORMANCE_TRACE` | set by report.mjs | file the shim appends one JSON line per story to. |
| `CONFORMANCE_SEAM_LOG` | unset | `1`: the shim prints one line per story to stderr. |

### Version skew

The checkout's HEAD is ahead of the npm release. Of the files run here, only `Query.test.ts` changed since the tag,
so its "pages by cursor, and clamps take to the declared maximum" fails against beta.88 when run from HEAD. To run
the tests as released:

```sh
npm run upstream:tag                 # git archive v2.0.0-beta.88 of the clone ALCHEMY_REPO names -> .upstream/v2.0.0-beta.88 (gitignored)
ALCHEMY_REPO=$PWD/.upstream/v2.0.0-beta.88 IMPL=upstream npm run report
```

The tree sits under this project, so Node's module resolution finds this project's `node_modules` from it, which
the verify suite needs.

## Contents

- [What runs](docs/what-runs.md)
- [How it is wired](docs/how-it-is-wired.md)
- [How the shim works](docs/how-the-shim-works.md)
