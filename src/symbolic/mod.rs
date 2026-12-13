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
//!
//! # Examples
//!
//! A risk score kept in its range by a hand-written `Symbolic`: outside a
//! proof, `Int` and `Str` are plain values, and `allowed` checks what
//! `fresh` assumes.
//!
//! ```
//! use alchemy_domain_test::prelude::*;
//! use alchemy_domain_test::symbolic::{assume, choose};
//!
//! #[derive(Clone, Debug, PartialEq)]
//! enum Risk { Unscored, Scored(Int) }
//!
//! impl Symbolic for Risk {
//!     fn fresh(name: &str) -> Risk {
//!         match choose(2) {
//!             0 => Risk::Unscored,
//!             _ => {
//!                 let score = Int::fresh(name);
//!                 assume(score >= 0 && score <= 100);
//!                 Risk::Scored(score)
//!             }
//!         }
//!     }
//!     fn allowed(&self) -> bool {
//!         match self {
//!             Risk::Unscored => true,
//!             Risk::Scored(score) => *score >= 0 && *score <= 100,
//!         }
//!     }
//! }
//!
//! let score = Int::new(40) + 2;
//! assert_eq!(score.get(), 42);
//! assert!(Risk::Scored(score).allowed() && !Risk::Scored(score * 3).allowed());
//! assert_eq!(Str::new("a-1").as_str(), "a-1");
//! ```

pub(crate) mod backend;
pub(crate) mod int;
pub(crate) mod str;
pub(crate) mod value;

use std::panic::Location;

/// Pick one of `among` shapes: an enum's variant, an `Option`'s presence, a
/// `Vec`'s length. A proof explores every one. See [the module's
/// example](crate::symbolic#examples).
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
/// See [the module's example](crate::symbolic#examples).
///
/// # Panics
/// Outside a proof, when `cond` is false.
#[track_caller]
pub fn assume(cond: bool) {
    if !cond {
        left_out();
    }
}

#[track_caller]
fn left_out() -> ! {
    match backend::current() {
        Some(backend) => backend.prune(),
        None => panic!("an assumed condition does not hold"),
    }
}
