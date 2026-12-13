//! Proofs of an aggregate's rules: what `Verify` reports of them ([`Proof`], each rule's
//! [`Verdict`] against each command), and, with the feature `prove`, the prover that makes them.
//!
//! The prover, `Prove`, proves an aggregate's rules by running its real `decide`, `evolve` and
//! rule code symbolically, with z3: the library's own `Aggregate`, `Handles`, `Invariant` and
//! `Transition`. The domain code is ordinary Rust over [`Int`](crate::symbolic::Int) and
//! [`Str`](crate::symbolic::Str) instead of `i64` and `String`. In a story those hold concrete
//! values; in a proof they hold symbols, and each comparison is a branch the explorer takes both
//! ways when both are reachable. `Verify::prove` takes one per aggregate. See
//! docs/proving-rules.md and docs/the-prover.md.
//!
//! # Requirements of the feature
//!
//! - `panic = "unwind"`, the default: a path ends by unwinding out of the domain's code (an
//!   assumption that does not hold, a branch not taken, a value the prover does not follow).
//!   Under `panic = "abort"` the feature does not compile.
//! - A target z3 publishes a prebuilt library for: Linux (glibc), macOS or Windows, on x86-64 or
//!   arm64. Its first build downloads it (about 67 MB), so it needs the network. Not wasm32.

mod gap;
mod proof;
#[cfg(feature = "prove")]
mod prover;
mod verdict;

pub use gap::Gap;
pub use proof::{CommandProof, Fits, Proof, Row, RuleProof};
#[cfg(feature = "prove")]
pub use prover::{EachSymbolicCommand, Limits, Prove, SymbolicCommands, Unsupported};
pub use verdict::{ContextValue, Counterexample, Death, Site, Verdict};
