Up: [conformance/RESULTS.md](../../RESULTS.md)

## (b) Wording: upstream says X / Rust says Y

None. The library's report takes a `Dialect` (src/story/dialect.rs), and the binding gives it upstream's (wasm/src/dialect.rs): values on the `expected`/`actual` lines as upstream's `show` (`[{"_tag":"Recorded"},...]`), values in the step list as upstream's `brief` (`Incremented { by: 2, total: 2 }`), `anyOrder(..)`/`inOrder(..)`, the hint `wrap them in Story.anyOrder(...)`, and how a real call ended as `{"_tag":"Success","value":...}`. Messages that were the same message in other words now use upstream's words in the library itself (`a policy or projection failed: ...`, `(use returned, failed or died)`), and a failed `provideWith` shows its error as `String(error)`. The shim does not rewrite any report text.

