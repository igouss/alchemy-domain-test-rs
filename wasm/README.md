# alchemy-domain-test-wasm

The JavaScript binding of `alchemy-domain-test` (its feature `wasm`, in `src/wasm/`), which this cdylib links
whole and `build.sh` turns into an npm package: the library's Story runtime, compiled to WebAssembly, for models
defined in JavaScript. Its blocks are named at run time, its values are JavaScript values, and its handlers are
JavaScript callbacks. It exists so that upstream's own tests can run against the Rust runtime
([conformance/](../conformance/README.md)). A model also runs outside a story: `createHost` is the library's `Host`.
The binding only translates.

## Build and run

```sh
wasm/build.sh          # cargo build --release --target wasm32-unknown-unknown, then wasm-bindgen into wasm/pkg and wasm/pkg-test
node wasm/smoke.mjs    # the smoke test: plain Node, no other packages
```

`build.sh` checks that the `wasm-bindgen` CLI has the version the workspace pins, and generates an ES module for
Node (`--target experimental-nodejs-module`) that reads the `.wasm` file next to it. `PROFILE=debug` builds
unoptimized. It also builds the crate with its `test-panic` feature into `wasm/pkg-test`, with a target directory
of its own so neither build undoes the other: only that build exports `testPanic(message)`, on which the smoke
test checks the panic hook, and the smoke test checks that `wasm/pkg` exports no such function. Neither package
is checked in.

`cargo xtask gates` builds, tests and lints the workspace without `wasm`, and lints the binding on its own, on the
host and on wasm32, at `deny` (wasm-bindgen's expansion allows clippy's groups, which a `forbid` refuses).

## The engine underneath

A JavaScript model is defined on the library's crate-private erased layer, `src/dynamic`, which the runtime, the
story runner and `Verify` run on and every typed block lowers into. So a JavaScript model is checked by the same
`build`, and its stories run and fail with the same texts, as a typed one. Values are `Val`s, blocks are named by
`Name`s, and a callback that throws returns a `Fault`, which halts the run where a typed model could only panic.
What only the binding needs (blocks, steps and host calls by name; a `Dialect` that writes a report in
upstream's terms) sits in a `binding` module beside what it extends, compiled with `wasm` alone, and unit-tested
there (`cargo test --package alchemy-domain-test --lib --features wasm`).

## Contents

- [The API](docs/the-api.md)
- [How the hard problems are solved](docs/how-the-hard-problems-are-solved.md)
- [Loose ends](docs/loose-ends.md)
