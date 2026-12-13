//! The prover: proves an aggregate's rules by running its code symbolically, with z3. It
//! supplies the symbolic side of [`Int`](crate::symbolic::Int) and [`Str`](crate::symbolic::Str)
//! (a backend it installs while it runs), and [`Prove`], which `Verify` takes.

#[cfg(panic = "abort")]
compile_error!(
    "the `prove` feature of alchemy-domain-test needs panic = \"unwind\": it ends a path by unwinding out of the domain's code"
);

mod commands;
mod contexts;
mod explore;
mod meaning;
mod proving;
#[cfg(test)]
mod tests;

pub(crate) use commands::{EachSymbolicCommand, SymbolicCommands};
pub(crate) use contexts::{EachSymbolicContext, MakeContext, SymbolicContext};
pub use explore::{Limits, Unsupported};
pub use proving::Prove;

/// docs/proving-rules.md and docs/the-prover.md, compiled and run as doctests: each Rust block in
/// them is a test of this module.
#[cfg(doctest)]
mod guides {
    #[doc = include_str!("../../../docs/the-prover.md")]
    struct TheProver;
    #[doc = include_str!("../../../docs/proving-rules.md")]
    struct ProvingRules;
}
