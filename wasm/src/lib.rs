//! The cdylib of `alchemy-domain-test`'s JavaScript binding, its module `wasm` (feature `wasm`),
//! which build.sh turns into wasm/pkg. See README.md for the API and the design.

// Links the binding's exports into the library: no code here names them.
extern crate alchemy_domain_test;

#[cfg(feature = "test-panic")]
mod test_panic;

#[cfg(feature = "test-panic")]
pub use test_panic::test_panic;
