# Contributing

## The one command

```sh
cargo xtask gates          # the fast tier: the file checks, fmt, tests, refusals, clippy and docs (each with the default features and with prove; the wasm binding's on the host and wasm32), public API, the derives' paths
cargo xtask gates full     # and the tests on the MSRV toolchain, the wasm build, its smoke test and the conformance run on it
```

Each check prints one line; the last line is `GATES: PASS (tier)` or `GATES: FAIL (the checks that failed)`,
and the exit code is non-zero on a failure. Each command's output is in `target/xtask/logs/<check>.log`. The gate
runs one heavy command at a time, cargo with four jobs and vitest with two workers, and never Kani or the
conformance `verify` suite. CI (`.github/workflows/ci.yml`) runs `cargo xtask gates full`.

The full tier needs what CI installs: the toolchain of the MSRV (`rust-version` in the root `Cargo.toml`), the `wasm32-unknown-unknown` target, `wasm-bindgen-cli` at the version
the root `Cargo.toml` pins (`[workspace.dependencies]`), Node with `npm install` run in `conformance/`, and upstream's checkout where
`ALCHEMY_REPO` points (see conformance/README.md). Every tier needs `cargo-public-api` 0.52.0 and the nightly CI pins
(`nightly-2026-12-11`), which it uses for rustdoc's JSON: another nightly can render the API snapshots
differently, or bring new lints.

Other commands: `cargo xtask public-api --update` rewrites the public API snapshots after a deliberate change and
says their sizes (the pins in `xtask/expected.toml` are edited by hand), `cargo xtask public-api` runs the public-api check alone, `cargo xtask refusals` runs the refusals' check alone, `cargo xtask derive-paths` the derive-paths check alone, `cargo xtask test-msrv` the tests on the MSRV toolchain alone, and `cargo xtask pre-commit` is the hook's check.
`RUSTDOCFLAGS="--cfg docsrs" cargo +nightly doc --no-deps --features prove,wasm` builds the docs as docs.rs
would with every feature, each feature's module marked with the feature it needs.

## The pre-commit hook

A full pass writes a stamp under `target/xtask/passed/`, named by the tree it checked: the id `git write-tree`
gives the working tree as `git add --all` would stage it, computed through an index of the gate's own (the real
index and the refs are left alone). `cargo xtask pre-commit` runs nothing heavy: it passes when the tree the
commit records (`git write-tree` of the index the commit is made from) has a stamp, and otherwise says
`run cargo xtask gates full`. Stage every change, run the full tier, then commit.

It is registered per clone, beside the owner's `token-budget` hook, with git's configuration-based hooks.
`cargo xtask install-hook` prints the two `git config --local` lines that register it and the two that remove it;
it runs none of them.

## What each check guarantees

[xtask/README.md](xtask/README.md) says what each check of the gate holds, and how far: soundly, as a tripwire, or with
a residue left to review.

## Failure texts

A test pins a failure text whole: a story's report, a `DefinitionError`, a `Verify` message, a host's or a driver's
error, a prover's verdict. Never a part of it (`contains`, `starts_with`, a `matches!` on the variant alone). A text
of one line is written in the test (`assert_eq!`); a text of more than one line is pinned in a file with
`assert_snapshot!("name", text)` (`tests/support/snapshot.rs`, included by `#[path]` in each test binary and in the
root library's unit tests). The file is `tests/snapshots/<module path>/<name>.txt` under the package's root, the
name the test's. Any difference fails the test with a line diff; a missing file fails it too.
`UPDATE_SNAPSHOTS=1 cargo test` writes the files from the texts: review the diff and commit it. Under `CI` it is
refused. The gate strips it, so a gate run never rewrites a snapshot; were one rewritten while the gate ran, the tree's
id would change and `tree-unchanged` would fail.

## What no mechanism checks

These need review; the nearest mechanical proxy, where there is one, is named.

- A `panic!` in new code: `clippy::panic` is not a lint here, because a test library's assertions panic by design
  and a failing story must print its report at the user's line (`std::panic::panic_any` is linted as `panic!` is,
  and `resume_unwind` skips the panic hook, so the report and the line would be lost). Proxy: `missing_panics_doc`
  makes every public function that can panic say when, under `# Panics`.
- Whether a public signature is an untyped escape hatch: the API snapshot makes every change visible, not right.
- A run-time death where a type could refuse, and a derive key read leniently: `compile_fail` doctests pin the
  refusals that exist; new code is design judgment.
- A second source of truth, duplicated logic, a comment that restates the code or justifies a workaround.
- Whether a test asserts anything (mutation testing is not used here).
- A claim of a guide with no test tag, and whether a tagged test pins its claim (`claims` checks only that the test
  exists). Likewise whether the tests a row of `conformance/traced/` names pin its upstream case, whether the list
  its phrase is in (and the step, for a planned one) is the right one for the case, whether a file
  `conformance/upstream.toml` marks not ported whole has no case the port has, what the cases of a file it lists
  `unread` are, and whether its scope leaves out an upstream test it should hold (it holds every test of the
  domain package and of what imports it, at the pin).
- A failure text pinned by a part of it, in code the survey of this rule has not seen: review.
- Divergence from upstream in what no upstream test case pins.
- A cargo configuration outside the repository (`~/.cargo/config.toml`) that adds compiler flags: the gate cannot
  see it; CI has none.
