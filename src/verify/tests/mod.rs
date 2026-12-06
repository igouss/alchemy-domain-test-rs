//! `Verify`'s own tests: with a stub prover, and over a model defined at
//! run time.

use crate::verify::{NotVerified, Report};

mod deaths;
mod driver;
mod dynamic;
mod prover;

const _: () = {
    const fn shared<T: Send + Sync>() {}
    shared::<Report>();
    shared::<NotVerified>();
};
