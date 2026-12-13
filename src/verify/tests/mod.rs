//! `Verify`'s own tests: with a stub prover, and over a model defined at
//! run time.

use crate::verify::{NotVerified, Report};

mod deaths;
mod driver;
mod driver_contexts;
#[cfg(feature = "wasm")]
mod dynamic;
mod lock_mode;
mod model_lock;
mod prover;

const _: () = {
    const fn shared<T: Send + Sync>() {}
    shared::<Report>();
    shared::<NotVerified>();
};
