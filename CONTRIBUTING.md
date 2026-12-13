# Contributing

## The one command

```sh
cargo xtask gates          # the fast tier: file checks, fmt, tests, refusals, clippy, docs and the public API, with each set of features
cargo xtask gates full     # and the tests on the MSRV toolchain, the wasm build, its smoke test and the conformance run on it
```

Each check prints one line, and the last says `GATES: PASS (tier)` or `GATES: FAIL (the checks that failed)`; each
command's output is in `target/xtask/logs/<check>.log`, which the next run overwrites. When a check fails, read the
logs its line names: they are kept in `target/xtask/logs/failed/<tree>-<n>/`, a new `n` for each failing run of a
tree. The gate runs one heavy command at a time, cargo with four jobs and vitest with two workers, so it fits a
laptop. CI (`.github/workflows/ci.yml`) runs the full tier.

The full tier needs what CI installs: the MSRV toolchain (`rust-version` in the root `Cargo.toml`), the
`wasm32-unknown-unknown` target, `wasm-bindgen-cli` at the version `[workspace.dependencies]` pins, Node with
`npm install` run in `conformance/`, and upstream's checkout where `ALCHEMY_REPO` points (see
[conformance/README.md](conformance/README.md)); without it the full tier fails at its first check, `upstream`,
before it builds anything. Every tier needs `cargo-public-api` 0.52.0 and the nightly CI
pins (`nightly-2026-12-11`) for rustdoc's JSON: another nightly can render the API snapshots differently.

`cargo xtask public-api --update` rewrites the API snapshots after a deliberate change; the pins in
`xtask/expected.toml` are edited by hand. `cargo xtask` with a check's name (`public-api`, `refusals`, `derive-paths`,
`typed-errors`, `home-paths`, `copies`, `comments`, `test-msrv`) runs that check alone.

## The pre-commit hook

A full pass writes a stamp under `target/xtask/passed/`, named by the tree it checked (`git write-tree` of the
working tree as `git add --all` would stage it, through an index of the gate's own). `cargo xtask pre-commit`
runs nothing heavy: it passes when the tree the commit records has a stamp. So stage every change, run the full
tier, then commit. `cargo xtask install-hook` prints the `git config --local` lines that register the hook, and
those that remove it; it runs none of them.

## What each check guarantees

[xtask/README.md](xtask/README.md) says what each check of the gate holds, and how far: soundly, as a tripwire, or
with a residue left to review.

## Failure texts

A test pins a failure text whole (a story's report, a `DefinitionError`, a `Verify` message, a host's or a
driver's error, a prover's verdict), never a part of it (`contains`, `starts_with`, a `matches!` on the variant
alone): a reworded failure is a change a reviewer sees. A text of
one line is written in the test (`assert_eq!`); a longer one is pinned in a file with
`assert_snapshot!("name", text)` (`tests/support/snapshot.rs`), under `tests/snapshots/<module path>/`.
`UPDATE_SNAPSHOTS=1 cargo test` writes the files: review the diff and commit it. Under `CI` it is refused, and the
gate never sets it.

## What no mechanism checks

These need review; the nearest mechanical proxy, where there is one, is named.

- A `panic!` in new code. `clippy::panic` is not a lint here: a test library's assertions panic by design, and a
  failing story must print its report at the user's line. Proxy: `missing_panics_doc` makes every public
  function that can panic say when.
- Whether a public signature is an untyped escape hatch: the API snapshot makes every change visible, not right.
- A run-time death where a type could refuse, and a derive key read leniently: `compile_fail` doctests and
  `xtask/refusals/` pin the refusals that exist; new code is design judgment.
- A second source of truth, duplicated logic, a comment that restates the code or justifies a workaround. Proxy:
  `comments` pins each crate's comment lines, so a new one raises a pin a reviewer sees.
- Whether a test asserts anything (mutation testing is not used here).
- A claim of a guide with no test tag, and whether a tagged test pins its claim. Likewise whether the tests a row
  of `conformance/traced/` names pin its upstream case, whether its phrase is in the right list (and step, for a
  planned one), whether a file `conformance/upstream.toml` marks not ported whole has no case the port has, what
  the cases of a file it lists `unread` are, and whether its scope leaves out a test it should hold.
- A failure text pinned by a part of it, in code the survey of this rule has not seen.
- Divergence from upstream in what no upstream test case pins.
- A cargo configuration outside the repository (`~/.cargo/config.toml`) that adds compiler flags: the gate cannot
  see it; CI has none.
