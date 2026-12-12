//! Proves an aggregate's rules by running its real `decide`, `evolve` and
//! rule code symbolically, with z3: the library's own `Aggregate`,
//! `Handles`, `Invariant` and `Transition`.
//!
//! The domain code is ordinary Rust over `alchemy_domain_test::symbolic::Int` and
//! `Str` instead of `i64` and `String`. In a story those hold concrete
//! values; in a proof they hold symbols, and each comparison is a branch the
//! explorer takes both ways when both are reachable. This crate supplies the
//! symbolic side of those values (a backend it installs while it runs), and
//! [`Prove`], a [`Prover`] for `Verify`. See the README.
//!
//! It re-exports nothing: what it proves with and what its proofs are made of
//! each have one home in `alchemy_domain_test`, the values in
//! [`symbolic`](alchemy_domain_test::symbolic) (`Int`, `Str`, `Symbolic`,
//! all three in its prelude) and the proofs in
//! [`verify::prover`](alchemy_domain_test::verify::prover).
//!
//! [`Prover`]: alchemy_domain_test::verify::prover::Prover

// A path ends by unwinding out of the domain's code (an assumption that does
// not hold, a branch not taken, a value the prover does not follow): it needs
// panics that unwind.
#[cfg(panic = "abort")]
compile_error!(
    "alchemy-domain-prove needs panic = \"unwind\": it ends a path by unwinding out of the domain's code"
);

mod explore;
mod meaning;
mod prove;

pub use explore::{Limits, Unsupported};
pub use prove::Prove;

/// The README and `docs/proving-rules.md` of the workspace, compiled and run as doctests: each
/// Rust block in them is a test of this crate.
#[cfg(doctest)]
mod guides {
    #[doc = include_str!("../README.md")]
    struct Readme;
    #[doc = include_str!("../../docs/proving-rules.md")]
    struct ProvingRules;
}
