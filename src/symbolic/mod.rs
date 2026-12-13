//! Values a proof can reason about: [`Int`](crate::Int) and [`Str`](crate::Str) (and
//! [`Timestamp`](crate::Timestamp), which holds an `Int`), made fresh and unknown by
//! [`Symbolic`](crate::Symbolic); and how a hand-written `Symbolic` picks a shape
//! ([`choose`]) and keeps a value in range ([`assume`]).
//!
//! Domain code is ordinary Rust over `Int` and `Str` instead of `i64` and
//! `String`. In a story, a test or production they hold concrete values and
//! never leave this crate: no dependency, no solver. A prover (the
//! `prove` feature's) installs a backend on its
//! thread while it runs the real `decide`, `evolve` and rule code: a value
//! built by [`Symbolic::fresh`](crate::Symbolic::fresh) then stands for a solver term, and each
//! comparison of one is a branch the prover takes both ways.

pub(crate) mod backend;
pub(crate) mod int;
pub(crate) mod str;
pub(crate) mod value;

use std::panic::Location;

/// Pick one of `among` shapes: an enum's variant, an `Option`'s presence, a
/// `Vec`'s length. A proof explores every one.
///
/// # Panics
/// Outside a proof: there is nothing to pick from.
#[track_caller]
#[must_use]
pub fn choose(among: usize) -> usize {
    let at = Location::caller();
    match backend::current() {
        Some(backend) => backend.choose(among, at),
        None => panic!("choose is for building values in a proof: none is running"),
    }
}

/// Only values where `cond` holds are ones the proof is about: in a proof,
/// a path where it is false is left out, not reported. Outside one it checks.
///
/// # Panics
/// Outside a proof, when `cond` is false.
#[track_caller]
pub fn assume(cond: bool) {
    if !cond {
        left_out();
    }
}

/// A path where an assumption does not hold: left out of a proof, a panic outside one.
#[track_caller]
fn left_out() -> ! {
    match backend::current() {
        Some(backend) => backend.prune(),
        None => panic!("an assumed condition does not hold"),
    }
}
