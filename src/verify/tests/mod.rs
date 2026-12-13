//! `Verify`'s own tests: with a stub prover, and over a model defined at
//! run time.

mod counting;
mod deaths;
mod driver;
mod driver_contexts;
#[cfg(feature = "wasm")]
mod dynamic;
mod lock_mode;
mod model_lock;
#[cfg(feature = "prove")]
mod prover;
#[cfg(feature = "prove")]
mod prover_deaths;
