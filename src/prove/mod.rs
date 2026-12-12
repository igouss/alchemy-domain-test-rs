//! The prover (feature `prove`): proves an aggregate's rules by running its real `decide`,
//! `evolve` and rule code symbolically, with z3: the library's own `Aggregate`, `Handles`,
//! `Invariant` and `Transition`.
//!
//! The domain code is ordinary Rust over [`Int`](crate::symbolic::Int) and
//! [`Str`](crate::symbolic::Str) instead of `i64` and `String`. In a story those hold concrete
//! values; in a proof they hold symbols, and each comparison is a branch the explorer takes both
//! ways when both are reachable. This module supplies the symbolic side of those values (a
//! backend it installs while it runs), and [`Prove`], a [`Prover`] for `Verify`. See
//! prove/README.md.
//!
//! It re-exports nothing: what it proves with and what its proofs are made of each have one
//! home, the values in [`symbolic`](crate::symbolic) (`Int`, `Str`, `Symbolic`, all three in
//! the prelude) and the proofs in [`verify::prover`](crate::verify::prover).
//!
//! # Requirements
//!
//! - `panic = "unwind"`, the default: a path ends by unwinding out of the domain's code (an
//!   assumption that does not hold, a branch not taken, a value the prover does not follow).
//!   Under `panic = "abort"` the feature does not compile.
//! - A target z3 publishes a prebuilt library for: Linux (glibc), macOS or Windows, on x86-64 or
//!   arm64. Its first build downloads it (about 67 MB), so it needs the network. Not wasm32.
//!
//! [`Prover`]: crate::verify::prover::Prover

#[cfg(panic = "abort")]
compile_error!(
    "the `prove` feature of alchemy-domain-test needs panic = \"unwind\": it ends a path by unwinding out of the domain's code"
);

mod explore;
mod meaning;
mod proving;

pub use explore::{Limits, Unsupported};
pub use proving::Prove;

/// prove/README.md and `docs/proving-rules.md`, compiled and run as doctests: each Rust block in
/// them is a test of this module.
#[cfg(doctest)]
mod guides {
    #[doc = include_str!("../../prove/README.md")]
    struct Readme;
    #[doc = include_str!("../../docs/proving-rules.md")]
    struct ProvingRules;
}
