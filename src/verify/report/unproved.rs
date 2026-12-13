//! Why a rule no sequence breaks is not proved, as a report says it.

#[cfg(feature = "prove")]
use crate::prove::Verdict;

use crate::verify::proving;

/// Why a rule no sequence breaks is not proved. The variants only a proof says (`Verdict`,
/// `Leaves`, `ReadByDecision`) come with the feature `prove`; a build without it makes none of
/// them, nor `Initially` or `StartsOutside`. See [`Verify`'s example](crate::Verify#examples).
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Unproved {
    /// No prover was given for its aggregate.
    NoProof,
    /// A decision's own rule: upstream's `Prove.decision`, which proves
    /// them, is not ported.
    Decision,
    /// A relation of the model: upstream's relation proof is not ported.
    Relation,
    /// Every command keeps it, and the initial state breaks it.
    Initially,
    /// Every command keeps it from a state its type allows, and the
    /// initial state is not one.
    StartsOutside,
    /// The proof fails on this command.
    #[cfg(feature = "prove")]
    Verdict {
        /// The command the proof fails on.
        command: &'static str,
        /// How the rule stands against it.
        verdict: Verdict,
    },
    /// Every command keeps it from a state its type allows, and this
    /// command may leave one it does not: no proof starts from there.
    #[cfg(feature = "prove")]
    Leaves {
        /// The command that may leave a state its type does not allow.
        command: &'static str,
        /// Its verdict on leaving one its type allows.
        verdict: Verdict,
    },
    /// The proof holds, and a decision of the model reads the aggregate and may record on it:
    /// no proof covers a decision.
    #[cfg(feature = "prove")]
    ReadByDecision {
        /// The aggregate the decision reads: `Account`.
        aggregate: &'static str,
        /// The decision's command: `Transfer`.
        decision: String,
    },
}

impl Unproved {
    pub(in crate::verify) fn lines(&self, indent: &str) -> Vec<String> {
        match self {
            Unproved::Decision => only_checked(indent, "a decision's rules are", "decision"),
            Unproved::Relation => only_checked(indent, "a relation is", "relation"),
            Unproved::Initially => vec![format!("{indent}not proved: the initial state breaks it")],
            Unproved::StartsOutside => vec![format!(
                "{indent}not proved: proved only from a state its type allows, and the initial state is not one"
            )],
            proof => proving::said(proof, indent),
        }
    }
}

fn only_checked(indent: &str, what: &str, prover: &str) -> Vec<String> {
    vec![format!("{indent}not proved: {what} only checked (the {prover} prover is not ported)")]
}
