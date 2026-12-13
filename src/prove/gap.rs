//! Where a proof of an aggregate falls short of the model as `Verify` runs it.

use std::fmt;

/// Where a proof of an aggregate falls short of the model as `Verify` runs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gap {
    /// A command the model's aggregate lists that the proof does not
    /// decide, or does not hold a rule against, whether or not anything
    /// sends it: the prover left it out.
    Command {
        /// The aggregate that lists it: `Account`.
        aggregate: &'static str,
        /// The command the proof leaves out.
        command: String,
    },
    /// A decision of the model reads the aggregate, and may record on it: a
    /// decision is not proved.
    Decision {
        /// The aggregate the decision reads: `Account`.
        aggregate: &'static str,
        /// The decision, which no proof covers.
        decision: String,
    },
}

impl fmt::Display for Gap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Gap::Command { aggregate, command } => write!(
                f,
                "{command} is a command of {aggregate} that the proof does not cover: its prover left it out"
            ),
            Gap::Decision { aggregate, decision } => write!(
                f,
                "the decision {decision} reads {aggregate} and may record on it, and a decision is not proved"
            ),
        }
    }
}
