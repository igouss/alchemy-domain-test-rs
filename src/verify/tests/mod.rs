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

/// What a verification returns, and what a host or a story fails with, moves across threads and
/// await points: a breach holds what it shows, owned, and a defect or a fault a value that is
/// `Send + Sync`.
const _: () = {
    const fn shared<T: Send + Sync>() {}
    const fn generic<O: Send + Sync, R: Send + Sync>() {
        shared::<crate::host::HostError<R>>();
        shared::<crate::saga::SagaStatus<O, R>>();
        shared::<crate::Exit<O, R>>();
    }
    shared::<Report>();
    shared::<NotVerified>();
    shared::<Rule>();
    shared::<Breach>();
    shared::<Sequence>();
    shared::<Answered>();
    generic::<(), ()>();
    shared::<crate::host::Failure>();
    shared::<crate::Defect>();
    shared::<crate::dynamic::Fault>();
    shared::<crate::dynamic::Halt>();
    shared::<crate::host::SagaDeath>();
    shared::<crate::story::StoryFailure>();
};
