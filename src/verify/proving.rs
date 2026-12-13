//! What `Verify` takes with the feature `prove`: a prover of each aggregate.

use super::Verify;
use crate::aggregate::Aggregate;
use crate::prove::{Prove, SymbolicCommands};
use crate::symbolic::Symbolic;

impl Verify {
    /// Prove an aggregate's rules: one that the prover proves for every command is `Proved`,
    /// and still searched. Call it once per aggregate.
    #[cfg_attr(docsrs, doc(cfg(feature = "prove")))]
    pub fn prove<A: Aggregate>(mut self, prover: Prove<A>) -> Self
    where
        A::State: Symbolic,
        A::Commands: SymbolicCommands<A>,
    {
        self.of.provers.push(Box::new(prover));
        self
    }
}
