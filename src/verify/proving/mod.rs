//! What `Verify` does with the feature `prove`: a prover of each aggregate proves its rules,
//! the report says how far each holds, and a lock keeps what each means.

mod lock;
mod prover;
mod standing;
mod unproved;

pub(in crate::verify) use lock::{Reader, readings};
pub(crate) use prover::{Comparison, Meaning, Proven, Prover};
pub(in crate::verify) use standing::proved;
pub(in crate::verify) use unproved::said;

use super::{Action, Report, Verify};
use crate::aggregate::Aggregate;
use crate::model::ModelDef;
use crate::prove::{Proof, Prove, SymbolicCommands};
use crate::story::story_lines;
use crate::symbolic::Symbolic;

use super::report::Ran;

/// What a command that dies does to a verification: one a prover finds
/// dying (an overflow, say) from a state the invariants allow, on inputs the
/// real code confirms. A death a sequence the search runs reaches fails the
/// verification whatever this says: the model's code never dies is broken.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Deaths {
    /// Shown in the report, with its counterexample as story steps, and not
    /// failing the verification by itself: upstream's `Verify`, which takes
    /// a handler that dies as keeping every rule.
    #[default]
    Shown,
    /// Each fails the verification, as it fails a proof
    /// ([`Proof::proved`](crate::prove::Proof::proved)) and upstream's `Prove`.
    Fail,
}

/// The provers a verification is given, one per aggregate, and what a death one finds does.
pub(in crate::verify) struct Provers {
    pub(in crate::verify) provers: Vec<Box<dyn Prover>>,
    deaths: Deaths,
}

impl Provers {
    /// None yet, and a death one finds shown.
    pub(in crate::verify) fn none() -> Provers {
        Provers { provers: Vec::new(), deaths: Deaths::Shown }
    }
}

/// What each prover said, per aggregate.
#[derive(Clone, Debug)]
pub(in crate::verify) struct Proofs(Vec<Proof>);

impl Verify {
    /// Prove an aggregate's rules: one that the prover proves for every command is `Proved`,
    /// and still searched. Call it once per aggregate.
    #[cfg_attr(docsrs, doc(cfg(feature = "prove")))]
    pub fn prove<A: Aggregate>(mut self, prover: Prove<A>) -> Self
    where
        A::State: Symbolic,
        A::Commands: SymbolicCommands<A>,
    {
        self.of.provers.provers.push(Box::new(prover));
        self
    }

    /// What a command a prover finds dying does to the verification:
    /// [`Deaths::Shown`] (the default, as upstream) or [`Deaths::Fail`].
    #[cfg_attr(docsrs, doc(cfg(feature = "prove")))]
    pub fn deaths(mut self, deaths: Deaths) -> Self {
        self.of.provers.deaths = deaths;
        self
    }
}

impl Report {
    /// What each prover given said, per aggregate: none for a driver's verification.
    #[cfg_attr(docsrs, doc(cfg(feature = "prove")))]
    #[must_use]
    pub fn proofs(&self) -> &[Proof] {
        match &self.ran {
            Ran::Model { proofs, .. } => &proofs.0,
            Ran::Driver(_) => &[],
        }
    }
}

/// Run every prover: the proofs, the command of each counterexample, and what of the check
/// they leave undone.
pub(in crate::verify) fn prove(provers: &Provers) -> (Proofs, Vec<Action>, Vec<String>) {
    let mut proofs: Vec<Proof> = Vec::new();
    let mut counterexamples = Vec::new();
    let mut undone = Vec::new();
    for prover in &provers.provers {
        let proven = prover.prove();
        if proofs.iter().any(|other| other.aggregate == proven.proof.aggregate) {
            undone.push(format!(
                "{} is proved by more than one prover: give Verify one for each aggregate",
                proven.proof.aggregate
            ));
        }
        counterexamples.extend(proven.counterexamples);
        proofs.push(proven.proof);
    }
    (Proofs(proofs), counterexamples, undone)
}

/// What of the check the proofs leave undone: a proof of what is not an aggregate of the model,
/// a command no state lets record an event, and with [`Deaths::Fail`], each command that dies.
pub(in crate::verify) fn undone(
    provers: &Provers,
    proofs: &Proofs,
    model: &ModelDef,
) -> Vec<String> {
    let mut undone = Vec::new();
    for proof in &proofs.0 {
        if model.aggregate(proof.aggregate).is_none() {
            undone.push(format!(
                "a proof is of {}, which is not an aggregate of the model {}",
                proof.aggregate, model.name
            ));
        }
        for command in &proof.commands {
            if command.accepted == Some(false) {
                undone.push(format!(
                    "{}.{} is never accepted: no state the invariants allow lets it record an event",
                    proof.aggregate, command.command
                ));
            }
            if let (Deaths::Fail, Some(death)) = (provers.deaths, &command.dies) {
                undone.push(format!(
                    "{}.{} dies from a state the rules allow: {}",
                    proof.aggregate, command.command, death.defect
                ));
            }
        }
    }
    undone
}

/// Each command a prover found dying, with its counterexample as a story, as a report shows it.
pub(in crate::verify) fn deaths(proofs: &Proofs) -> Vec<String> {
    let mut lines = Vec::new();
    for proof in &proofs.0 {
        for command in &proof.commands {
            if let Some(death) = &command.dies {
                let c = &death.counterexample;
                lines.push(format!(
                    "  ! {}.{} dies: {}, on {} from {}, a state the rules allow",
                    proof.aggregate, command.command, death.defect, c.command, c.state
                ));
                if !c.steps.is_empty() {
                    lines.extend(story_lines(&c.steps, "      "));
                }
            }
        }
    }
    lines
}
