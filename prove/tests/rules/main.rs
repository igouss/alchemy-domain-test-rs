//! One small aggregate per verdict and feature: ordinary Rust (helper
//! functions, closures, iterators, `match` on an enum state) run unmodified
//! over `Int`. Each topic's aggregates are in its file.

mod clock;
mod confirmed;
mod contexts;
mod not_followed;
mod ranges;
mod readouts;
#[path = "../../../tests/support/snapshot.rs"]
mod snapshot;
mod verdicts;

use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
struct Tally {
    seen: Int,
}
