//! The cdylib of `alchemy-domain-test`'s JavaScript binding, its module `wasm` (feature `wasm`),
//! which build.sh turns into wasm/pkg. See README.md for the API and the design.

// Links the binding's exports into the library: no code here names them.
extern crate alchemy_domain_test;

/// Panic, for the smoke test of the panic hook: only in a build with the
/// `test-panic` feature (wasm/pkg-test). It leaves the module unusable.
///
/// # Panics
/// Always, with `message`: that is what it is for.
#[cfg(feature = "test-panic")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = testPanic)]
pub fn test_panic(message: &str) {
    panic!("{message}");
}
