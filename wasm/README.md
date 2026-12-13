# alchemy-domain-test-wasm

The JavaScript binding of `alchemy-domain-test`: its feature `wasm` (module `wasm`, in `src/wasm/`), which this
crate, a cdylib of a few lines, links whole and `build.sh` turns into the npm package. It is the Story runtime of `alchemy-domain-test` (the Rust port of `@alchemy.run/domain`'s testing framework),
compiled to WebAssembly, for models defined in JavaScript. Aggregates, commands, views, policies,
projections, streams, sagas, signals and external operations are named at run time; their states, events,
commands, rejections and replies are JavaScript values; `decide`, `evolve`, `reply`, a view's `keyOf` and
`evolve`, a policy's `react`, a projection's `project`, a saga's `run` and the adapters of real calls are JavaScript callbacks.

The stories run on the library's own runtime: `src/runtime` (tasks, the driver, `Effects`), `src/story`
(the step runner, `explore.rs`'s replay of every order of concurrent work, `expected.rs`'s matching,
`report.rs`'s failure report). A model also runs outside a story, driven by its caller: `createHost` is
the library's `Host` (`src/host`, upstream's `InMemory` platform with its `Control`). The binding only translates.

## Build and run

```sh
wasm/build.sh          # cargo build --release --target wasm32-unknown-unknown, then wasm-bindgen into wasm/pkg (and wasm/pkg-test)
node wasm/smoke.mjs    # the smoke test: plain Node, no other packages (its topics are wasm/smoke/*.mjs)
```

`build.sh` finds the `wasm-bindgen` CLI on `PATH` (or in `~/.cargo/bin`), checks that it has the version the workspace pins (`=0.2.130` in
the root `Cargo.toml`'s `[workspace.dependencies]`), builds, and generates the glue with `--target experimental-nodejs-module`: `wasm/pkg` is
an ES module for Node (`import { defineModel, runStory } from "<repo>/wasm/pkg/alchemy_domain_test_wasm.js"`),
which reads the `.wasm` file next to it when it is imported. `PROFILE=debug wasm/build.sh` builds unoptimized.
`wasm/pkg` is generated: it is not checked in.

`build.sh` then builds the crate again with its `test-panic` feature, into `wasm/pkg-test` (with a target
directory of its own, `target/wasm-test-panic`, so that neither build undoes the other). Only that build
exports `testPanic(message)`, which panics: the smoke test (`wasm/smoke/panics.mjs`) checks the panic hook on it, as a module instance of
its own, and checks that `wasm/pkg` exports no such function. `wasm/pkg-test` is not checked in either.

The crate is a member of the repository's Cargo workspace, and turns the library's `wasm` feature on wherever it
is built: `cargo xtask gates` builds, tests and lints the workspace without it, and lints the binding on its own,
at the workspace's `deny`, with
`cargo clippy --package alchemy-domain-test --package alchemy-domain-test-wasm --features alchemy-domain-test/wasm,alchemy-domain-test-wasm/test-panic`,
on the host and with `--target wasm32-unknown-unknown`.

## The engine underneath

A JavaScript model is defined on the library's erased layer, `src/dynamic`: the one the runtime, the story
runner and `Verify` run on, which every typed block lowers into (`Aggregate` into an `AggregateSpec`, a view
into a `ViewSpec`, ...). It is crate-private: the binding is its only caller outside the crate's own types, so a
JavaScript model is checked by the same `build`, and its stories run and fail with the same texts, as a typed
one. Values are `Val`s (a JavaScript value, erased), blocks are named by `Name`s, and a callback that throws
returns a `Fault`, which halts the run where a typed model could only panic.

What only the binding needs (blocks, operations, story steps and host calls by name; a `Dialect` that writes a
report in JavaScript's terms) is in a `binding` module beside what it extends, compiled with the feature
`wasm` alone. Its tests are unit tests of those modules: `cargo test --package alchemy-domain-test --lib
--features wasm`, which `cargo xtask gates` runs and pins.

## Contents

- [The API](docs/the-api.md)
- [How the hard problems are solved](docs/how-the-hard-problems-are-solved.md)
- [Loose ends](docs/loose-ends.md)
