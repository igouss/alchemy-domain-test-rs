//! One small aggregate per verdict and feature: ordinary Rust (helper
//! functions, closures, iterators, `match` on an enum state) run unmodified
//! over `Int`. Each topic's aggregates are in its file.

/// A command of these tests: nothing to reply.
macro_rules! command {
    ($command:ty, $rejection:ty) => {
        impl Command for $command {
            const NAME: &'static str = stringify!($command);
            type Rejection = $rejection;
            type Reply = ();
            type Context = ();
        }
    };
}

mod clock;
mod not_followed;
mod ranges;
mod verdicts;

use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
pub struct Tally {
    pub seen: Int,
}
