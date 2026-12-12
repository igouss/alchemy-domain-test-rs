# Contributing

## The one command

```sh
cargo xtask gates          # the fast tier: the file checks, fmt, tests, refusals, clippy (host and wasm32), docs, public API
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

Other commands: `cargo xtask public-api --update` rewrites the public API snapshots after a deliberate change and
says their sizes (the pins in `xtask/expected.toml` are edited by hand), `cargo xtask public-api` runs the public-api check alone, `cargo xtask refusals` runs the refusals' check alone, and `cargo xtask pre-commit` is the hook's check.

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
| | `unreachable_pub`, `private_interfaces` and `private_bounds` are `forbid` in `[workspace.lints]`, so in every crate, the wasm binding included: an item marked `pub` that no path from outside its crate reaches fails to compile (``unreachable `pub` item``; it is `pub(crate)` or `pub(super)`), and so does a reachable signature or bound that names an item less visible than itself: `pub` marks only what a user can reach. | SOUND |
| | `clippy::{unwrap_used, expect_used, unreachable, todo, unimplemented, dbg_macro, print_stdout, print_stderr, panic_in_result_fn, missing_panics_doc, missing_errors_doc}` are `deny`: code that uses them does not compile. The gate's `clippy` check runs clippy on every crate but the wasm binding with each of them forbidden (`--forbid`, the list read from `[workspace.lints.clippy]`'s `deny` entries), so an `allow` or `expect` of one there is a compile error (E0453). In `[workspace.lints]` they stay `deny`, and the wasm binding (`clippy-wasm-host`, `clippy-wasm`) is linted at `deny`: wasm-bindgen 0.2.130 expands the `extern "C"` import block in `wasm/src/js.rs` with `#[allow(clippy::all, clippy::nursery, clippy::pedantic, clippy::restriction)]`, which a forbid of any of them refuses (E0453), so there an `allow` of one compiles and only the tripwire catches it. | SOUND for every crate but wasm; TRIPWIRE for an `allow` in wasm |
| | `clippy.toml` sets `avoid-breaking-exported-api = false`: exported items are linted as any other, so making an item public does not quiet a lint. | SOUND |
| | `clippy.toml` lets test code unwrap and expect (`allow-unwrap-in-tests`, `allow-expect-in-tests`): a panic is how a test fails, and `?` would lose its line. Clippy counts as test code a `#[test]` fn, a `#[cfg(test)]` item, and every file of the root package's `tests/`, helpers included; helpers in `prove/tests/` are linted. | the scoping is clippy's |
| lint-tables | Every member's `Cargo.toml`, and the root's, has `[lints]` exactly `workspace = true` (read as TOML); no lint in `[workspace.lints]` is at `allow`. | SOUND |
| lint-config | `clippy.toml` holds only the three settings above, at those values; no other `clippy.toml`, `.clippy.toml` or `.cargo/config` is in the tree; `.cargo/config.toml` holds only the `xtask` alias. The gate runs cargo without `RUSTFLAGS`-like variables, `RUSTDOCFLAGS` (but its own `-D warnings`) and `CLIPPY_CONF_DIR`, and without `UPDATE_SNAPSHOTS` and `UPDATE_VERIFY_LOCK`, so its tests compare snapshots and lock files and never rewrite them. | SOUND inside the repository |
| size | No file a commit of the tree would hold is over 18000 bytes, but those `.gitattributes` marks `linguist-generated` (lockfiles, the API snapshots), as the commit hook exempts them. | SOUND |
| tripwire | No `#[allow`/`#![allow`/`#[expect`/`#![expect`, `allow(` (a `cfg_attr`), `expect(clippy`, `doc(hidden)`, `TODO` or `FIXME` in Rust, and no `allow` in a manifest. | TRIPWIRE |
| doc-blocks | Every code block of every markdown file names its language; no Rust block (`rust`, or only rustdoc's words such as `should_panic`) is marked `ignore` or `no_run`; each markdown file with a Rust block, and each guide under `docs/`, is the doc of an item through `#[doc = include_str!(..)]` (`src/lib.rs` and `prove/src/lib.rs`, under `cfg(doctest)`), so `test` runs every block. | SOUND for the blocks it finds; a block labelled `text` is not Rust and is not run |
| fmt, test, clippy, clippy-wasm-host, clippy-wasm, doc | `cargo fmt --check`; `cargo test --workspace` exits 0 (the sum of its `test result` lines is printed); clippy (on the host, the wasm binding on the host, and on wasm32) exits 0 with no warning; rustdoc with `-D warnings`. | SOUND for what each tool checks |
| claims | Run after `test`, on its log (one older than the run fails the check). Each test tag in a markdown file, an HTML comment `test: file.rs::path::name` (a test) or `test: file.rs - path::to::item (compile fail)` (a doctest, as `cargo test` names it, its line left out), names a file that exists and a test or doctest this run's `cargo test` ran. A guide tags each behaviour it claims with the test that pins it. | RESIDUE: a tag is checked; a behaviour a guide states with no tag is invisible (no marked form catches it: a tag is the mark, and a sentence written outside any form is as invisible), and whether the test pins the claim is review |
| refusals | Each fixture in `xtask/refusals/` is a program a user could write that must not compile: a story's `when`, query and read without the request context they declare, a `provide` of what is not a request context, a guarded view and a guarded stream registered without a validator, and a context and a rejection written out as their default in a derive's attribute. The check writes a crate with a binary per fixture under `target/xtask/refusals/`, on the workspace's crates by path and the root `Cargo.lock`, and runs `cargo check -j4 --offline` on each binary in turn in the shared target directory. Each must fail, and its first error's message line, with that error's first `= note:` line, must be its `<fixture>.expected`, exactly. | SOUND for the text of each refusal a fixture holds; a refusal with no fixture is not checked |
| public-api | Each published crate's API, as `cargo public-api` lists it (blanket and auto trait impls left out), is its snapshot in `xtask/public-api/`, and its size is its pins in `xtask/expected.toml`'s `[public-api.<crate>]`: `lines`, the listing's line count, for each crate, and `learn`, its things to learn, for `alchemy-domain-test`. A thing to learn is a struct, enum, union, trait, type alias, function or macro a module of the crate declares or re-exports, the prelude's left out; a re-export with the name of a trait in the trait's module is its derive, counted with the trait; methods, fields, variants, associated items and impls are their type's. The derive and prove crates pin their lines only: the derive's macros are counted where `alchemy-domain-test` re-exports them, and prove's types are not counted. The check's line says the numbers (`public-api: alchemy-domain-test teaches 364 things, 5673 lines, ..; as pinned (SOUND)`). A listing that is not its snapshot fails with its first line that differs; a number that is not its pin fails with `public-api: things to learn is N, pinned M: a change to the API changes xtask/public-api/<crate>.txt and its pins in xtask/expected.toml, in the same commit` (or `the line count is N`). `--update` writes the snapshots, never the pins. | SOUND that the change is a committed diff, and that its size is a number a commit changes by hand |
| wasm-build | `wasm/build.sh` exits 0, says `built` for both packages, and both `*_bg.wasm` are newer than the run's start; otherwise smoke and conformance are not run. | SOUND |
| smoke | `node wasm/smoke.mjs` exits 0 and its count is `xtask/expected.toml`'s, exactly. | SOUND |
| conformance | `npm run report:wasm` exits 0, both of its results files are newer than the run's start, and `conformance/scripts/count-wasm.mjs` counts exactly what `xtask/expected.toml` says. | SOUND for what it runs |
| traced | Run after `conformance`, on its results and `test`'s log. `conformance/upstream.toml` pins the upstream commit (CI checks it out) and says which upstream test files are in scope, by glob, and which of them are not ported whole, each group with its phrase of a list of what is not ported: its `files`, which the reader of test files reads, and its `unread`, which it cannot. The check lists the files at that commit (`git ls-tree`, in the checkout the run read, which must be at the commit and unchanged) and holds every case of every file in scope to one state: it passed on the wasm runtime in this run (`count-wasm.mjs --cases`); or a row of the one table of `conformance/traced/` for its file names the Rust tests that pin it (each run by `cargo test`), a phrase of a list of what is not ported, or both; or its file is not ported whole, and then no case of it passes on wasm, no table traces it, and the reader reads it, unless its group lists it `unread` and the reader cannot. A file not ported whole is one every case of which is not ported for its group's reason; a file the reader cannot read whose cases are not all of one reason is traced case by case, listed by hand. What is not ported is three lists, each a page `docs/what-is-not-ported.md` links: planned (`docs/not-ported-planned.md`: features to build), not applicable to a Rust test library (`docs/not-ported-not-applicable.md`) and Rust idioms (`docs/not-ported-rust-idioms.md`). A phrase of a row or a group is in exactly one of them, found by its text with whitespace made single spaces, and that list is the case's (or the file's). The planned page is in steps of the plan, each a section whose `### ` heading names its step before a colon (`### P3: Reads that catch up`): a planned phrase is in exactly one step's sections, and that step is the case's (or the file's). The check's line counts the cases: `cases=N (on wasm a; tests b; not ported: planned p (P3 .., P4 .., ..), not applicable q, idiom r; both: planned .. (..), not applicable .., idiom ..), files not ported whole: planned .. (..), not applicable .., idiom .. (unread u)`, where `both` counts the rows that name tests and a phrase, by the phrase's list, the planned by step in the page's order, and `unread` the files not ported whole that the reader cannot read and a table cannot list by hand. A run file's cases are the run's. A table lists by hand the cases of a file the reader cannot read: its `helper` names the function each case is a call of, and its `describe` the titles of the describes the calls are in, outermost first; each describe's title and each row's own title (its name after them) is a plain string of the file, and the file calls `helper` (a function, or a member's path such as `test.provider`; not as a member of something else, nor in its declaration) once per row, each call placed where it runs once (at the top level or directly in a describe's callback; one in a loop, a condition, a function or an arrow written without braces fails, naming its line, as a test call there does). Such a file is one the reader cannot read and the run did not run. Every other file's cases are read from its text (`xtask/src/cases.rs`), which fails, naming the line, on what it cannot read exactly: a title that is not a plain string, `.each` or another call it does not know, a test call in a loop, a condition or a function (a `layer(services)("title", (it) => ..)` call is read as a describe), test functions imported under another name, a relative import that declares tests, a file with no test call. A case in no state, a row of no case or of a case that passes on wasm, a case traced twice or named twice, a glob that matches nothing, a phrase in no list or in two, a planned phrase in no step or in two, and a file in the wrong one of `files` and `unread` each fail it. The rig's own tests (`conformance/seam/`) are not upstream's, and are left out. | SOUND that every case in scope is in a state but those of the `unread` files, and that a table listed by hand has a row per call of its helper; RESIDUE whether the tests pin it, whether a phrase's list (and step) is the right one for the case, whether a file not ported whole has no case the port has, whether a file listed by hand makes a case other than by its helper, the cases of an `unread` file, and what the scope leaves out |
| tree-unchanged | `git status` and the tree's id are the same at the run's end as at its start: nothing was edited while it ran. | SOUND |
| pre-commit | A commit's tree passed the full tier. | SOUND against a red commit made by mistake; `--no-verify` or a stamp written by hand pass it, and CI catches those |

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
