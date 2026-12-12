# Contributing

## The one command

```sh
cargo xtask gates          # the fast tier: the file checks, fmt, tests, clippy (host and wasm32), docs, public API
cargo xtask gates full     # and the wasm build, its smoke test and the conformance run on it
```

Each check prints one line; the last line is `GATES: PASS (tier)` or `GATES: FAIL (the checks that failed)`,
and the exit code is non-zero on a failure. Each command's output is in `target/xtask/logs/<check>.log`. The gate
runs one heavy command at a time, cargo with four jobs and vitest with two workers, and never Kani or the
conformance `verify` suite. CI (`.github/workflows/ci.yml`) runs `cargo xtask gates full`.

The full tier needs what CI installs: the `wasm32-unknown-unknown` target, `wasm-bindgen-cli` at the version
`wasm/Cargo.toml` pins, Node with `npm install` run in `conformance/`, and upstream's checkout where
`ALCHEMY_REPO` points (see conformance/README.md). Every tier needs `cargo-public-api` 0.52.0 and the nightly CI pins
(`nightly-2026-12-11`), which it uses for rustdoc's JSON: another nightly can render the API snapshots
differently, or bring new lints.

Other commands: `cargo xtask public-api --update` rewrites the public API snapshots after a deliberate change,
`cargo xtask public-api` compares them alone, and `cargo xtask pre-commit` is the hook's check.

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

SOUND: no rewording passes it. TRIPWIRE: mechanical, but text written another way passes it.

| check | what it holds | kind |
| --- | --- | --- |
| lint levels | `unsafe_code` and `missing_docs` are `forbid` in `[workspace.lints]`: an `allow` or `expect` of either is a compile error (E0453). | SOUND |
| | `clippy::{unwrap_used, expect_used, unreachable, todo, unimplemented, dbg_macro, print_stdout, print_stderr, panic_in_result_fn, missing_panics_doc, missing_errors_doc}` are `deny`: code that uses them does not compile. The gate's `clippy` check runs clippy on every crate but the wasm binding with each of them forbidden (`--forbid`, the list read from `[workspace.lints.clippy]`'s `deny` entries), so an `allow` or `expect` of one there is a compile error (E0453). In `[workspace.lints]` they stay `deny`, and the wasm binding (`clippy-wasm-host`, `clippy-wasm`) is linted at `deny`: wasm-bindgen 0.2.130 expands the `extern "C"` import block in `wasm/src/js.rs` with `#[allow(clippy::all, clippy::nursery, clippy::pedantic, clippy::restriction)]`, which a forbid of any of them refuses (E0453), so there an `allow` of one compiles and only the tripwire catches it. | SOUND for every crate but wasm; TRIPWIRE for an `allow` in wasm |
| | `clippy.toml` sets `avoid-breaking-exported-api = false`: exported items are linted as any other, so making an item public does not quiet a lint. | SOUND |
| | `clippy.toml` lets test code unwrap and expect (`allow-unwrap-in-tests`, `allow-expect-in-tests`): a panic is how a test fails, and `?` would lose its line. Clippy counts as test code a `#[test]` fn, a `#[cfg(test)]` item, and every file of the root package's `tests/`, helpers included; helpers in `prove/tests/` are linted. | the scoping is clippy's |
| lint-tables | Every member's `Cargo.toml`, and the root's, has `[lints]` exactly `workspace = true` (read as TOML); no lint in `[workspace.lints]` is at `allow`. | SOUND |
| lint-config | `clippy.toml` holds only the three settings above, at those values; no other `clippy.toml`, `.clippy.toml` or `.cargo/config` is in the tree; `.cargo/config.toml` holds only the `xtask` alias. The gate runs cargo without `RUSTFLAGS`-like variables, `RUSTDOCFLAGS` (but its own `-D warnings`) and `CLIPPY_CONF_DIR`. | SOUND inside the repository |
| size | No file a commit of the tree would hold is over 18000 bytes, but those `.gitattributes` marks `linguist-generated` (lockfiles, the API snapshots), as the commit hook exempts them. | SOUND |
| tripwire | No `#[allow`/`#![allow`/`#[expect`/`#![expect`, `allow(` (a `cfg_attr`), `expect(clippy`, `doc(hidden)`, `TODO` or `FIXME` in Rust, and no `allow` in a manifest. | TRIPWIRE |
| fmt, test, clippy, clippy-wasm-host, clippy-wasm, doc | `cargo fmt --check`; `cargo test --workspace` exits 0 (the sum of its `test result` lines is printed); clippy (on the host, the wasm binding on the host, and on wasm32) exits 0 with no warning; rustdoc with `-D warnings`. | SOUND for what each tool checks |
| public-api | Each published crate's API, as `cargo public-api` lists it (blanket and auto trait impls left out), is its snapshot in `xtask/public-api/`: a change to the API is a change to that file in the same commit. | SOUND that the change is a committed diff |
| wasm-build | `wasm/build.sh` exits 0, says `built` for both packages, and both `*_bg.wasm` are newer than the run's start; otherwise smoke and conformance are not run. | SOUND |
| smoke | `node wasm/smoke.mjs` exits 0 and its count is `xtask/expected.toml`'s, exactly. | SOUND |
| conformance | `npm run report:wasm` exits 0, both of its results files are newer than the run's start, and `conformance/scripts/count-wasm.mjs` counts exactly what `xtask/expected.toml` says. | SOUND for what it runs |
| tree-unchanged | `git status` and the tree's id are the same at the run's end as at its start: nothing was edited while it ran. | SOUND |
| pre-commit | A commit's tree passed the full tier. | SOUND against a red commit made by mistake; `--no-verify` or a stamp written by hand pass it, and CI catches those |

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
- Divergence from upstream beyond what the conformance run executes.
- A cargo configuration outside the repository (`~/.cargo/config.toml`) that adds compiler flags: the gate cannot
  see it; CI has none.
