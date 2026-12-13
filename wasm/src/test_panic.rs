//! What only the smoke test's build (wasm/pkg-test) exports.

/// Panic, for the smoke test of the panic hook: only in a build with the
/// `test-panic` feature (wasm/pkg-test). It leaves the module unusable.
///
/// # Panics
/// Always, with `message`: that is what it is for.
#[wasm_bindgen::prelude::wasm_bindgen(js_name = testPanic)]
pub fn test_panic(message: &str) {
    panic!("{message}");
}
