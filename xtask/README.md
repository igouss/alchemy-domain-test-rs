# xtask: the gate

`cargo xtask gates [fast|full]`, the one command [CONTRIBUTING.md](../CONTRIBUTING.md) describes, and the pre-commit
check and the public API snapshots beside it. This page says what each check holds, and how far; the code of
each check says how.

## What each check guarantees

SOUND: no rewording passes it. TRIPWIRE: mechanical, but text written another way passes it. RESIDUE: what is
left to review.

| check | what it holds | kind |
| --- | --- | --- |
| lint levels | `unsafe_code`, `missing_docs`, `unreachable_pub`, `private_interfaces` and `private_bounds` are `forbid` in `[workspace.lints]`: `pub` marks only what a user can reach, and nothing relaxes them (E0453). | SOUND |
| | The clippy lints `[workspace.lints.clippy]` denies (`unwrap_used`, `expect_used`, `missing_panics_doc`, ..) are forbidden in the `clippy` runs of every crate but the wasm binding, so an `allow` of one is a compile error there. wasm-bindgen 0.2.130 expands its import blocks with an `allow` of every clippy group, which a forbid refuses, so the binding is linted at `deny`. | SOUND but in the wasm binding, where the tripwire catches an `allow` |
| | `clippy.toml` lints exported items as any other (`avoid-breaking-exported-api = false`), and lets test code unwrap and expect: a panic is how a test fails. | SOUND; what counts as test code is clippy's |
| lint-tables, lint-config | Every manifest's `[lints]` is exactly `workspace = true`, and no lint there is at `allow`. `clippy.toml` holds only the settings above; no other clippy or cargo configuration is in the tree; the gate runs cargo without flag variables, and without `UPDATE_SNAPSHOTS` and `UPDATE_VERIFY_LOCK`, so a gate run never rewrites a snapshot or a lock. | SOUND inside the repository |
| size | No file is over 18000 bytes but those `.gitattributes` marks `linguist-generated`: the owner's commit hook refuses 20000. | SOUND |
| guide-sizes | Each guide (the README, CONTRIBUTING.md, every page of `docs/` and `docs/prover/`, the READMEs of `wasm/`, `xtask/` and `conformance/`, and [traced.md](traced.md)) is at most the bytes `[guides]` of `xtask/expected.toml` pins for it, and every guide has a pin and every pin a guide. A guide holds what the code cannot say, so one that grows changes its pin by hand, in the same commit; one that shrinks passes, and the check says to lower its pin. | SOUND that growth is a committed choice; RESIDUE what the guide says |
| tripwire | No `#[allow`, `#![allow`, `#[expect`, `#![expect`, `allow(` (a `cfg_attr`), `doc(hidden)`, `TODO` or `FIXME` in Rust, and no `allow` in a manifest. A `cfg` of a feature gates only a module, a re-export of one or a variant of a `non_exhaustive` enum, and one of `test` only a module: no item is compiled in some builds only. | TRIPWIRE |
| fmt, test, test-prove, test-wasm, clippy, clippy-prove, clippy-wasm-host, clippy-wasm, doc, doc-prove, doc-wasm | `cargo fmt --check`; the workspace tested, linted and documented with the default features and with `prove`, and the binding with `wasm` (its unit tests, and clippy on the host and wasm32). As many tests pass as `[tests]` of `xtask/expected.toml` pins, so a test that stops running fails the gate. Clippy warns of nothing; rustdoc runs with `-D warnings`. | SOUND for what each tool checks, and that each set's tests ran |
| test-msrv, test-msrv-prove | The full tier's: `test` and `test-prove` again on the toolchain `rust-version` names, with the workspace's lints and the same pins. | SOUND |
| doc-blocks | Run after the tests, on their logs. Every code block of every markdown file names its language; no Rust block (`rust`, or only rustdoc's words) is marked `ignore` or `no_run`; and every Rust block is a doctest this run's `test` or `test-prove` ran, found by its file and line in their logs: a block in a file no item's doc includes (`src/lib.rs`'s `mod guides`, `src/prove/prover/mod.rs` for the prover's guide) fails. | SOUND for the blocks it finds; an indented code block is not read |
| claims | Run after the tests, on their logs. Each test tag of a markdown file, an HTML comment `test: file.rs::path::name` (or a doctest, as `cargo test` names it), names a test this run ran. | RESIDUE: a claim with no tag, and whether the test pins the claim |
| refusals | Each fixture in `xtask/refusals/` is a program a user could write that must not compile, refused with the first error its `.expected` holds, and with no text its `.forbids` lists. | SOUND for each refusal a fixture holds |
| public-api | Each published crate's API, and what each feature adds, is its snapshot in `xtask/public-api/`, at the sizes `[public-api]` of `xtask/expected.toml` pins: its lines (the prelude's left out), and its things to learn, each struct, enum, union, trait, type alias, function or macro, and those at the root. Every path a signature names is public; every item has one path; the prelude is the root. `--update` writes the snapshots, never the pins. | SOUND that a change to the API is a committed diff of a size a commit changes by hand |
| derive-paths | Each path into the main crate a derive writes is written whole, names an item the API snapshot lists, and not one of the support items no user writes. | TRIPWIRE: a path built another way is not read |
| wasm-build, smoke, conformance | `wasm/build.sh` builds both packages; `node wasm/smoke.mjs` and the conformance run on the wasm runtime pass exactly as many as `xtask/expected.toml` pins. | SOUND for what they run |
| traced | Every case of upstream's tests in scope passed on the wasm runtime, is traced to the Rust tests that pin it or to what is not ported, or is in a file not ported whole: [traced.md](traced.md). | SOUND that every case is in a state; RESIDUE whether the state is right |
| tree-unchanged | Nothing was edited while the gate ran. | SOUND |
| pre-commit | A commit's tree passed the full tier. | SOUND against a red commit made by mistake; `--no-verify` passes it, and CI catches that |
