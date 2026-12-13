//! `Verify`'s own tests: with a stub prover, and over a model defined at
//! run time.

use crate::verify::{Answered, Breach, NotVerified, Report, Rule, Sequence};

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

/// What a verification returns moves across threads and await points: a breach holds what it
/// shows, owned.
const _: () = {
    const fn shared<T: Send + Sync>() {}
    shared::<Report>();
    shared::<NotVerified>();
    shared::<Rule>();
    shared::<Breach>();
    shared::<Sequence>();
    shared::<Answered>();
};
