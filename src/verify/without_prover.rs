//! What `Verify` does without the feature `prove`: no prover is given, so no rule is proved,
//! and a lock keeps each rule as it is written only.

use super::Action;
use super::report::only_checked;
use crate::dynamic::AggregateSpec;
use crate::model::ModelDef;
use std::collections::BTreeMap;

/// The provers a verification is given: none, without the feature.
pub(in crate::verify) struct Provers;

impl Provers {
    /// None.
    pub(in crate::verify) fn none() -> Provers {
        Provers
    }
}

/// What the provers said: nothing, without the feature.
#[derive(Clone, Debug)]
pub(in crate::verify) struct Proofs;

/// A rule a prover reads: none is, without the feature.
pub(in crate::verify) enum Reader {}

impl Reader {
    /// What the rule means now.
    pub(in crate::verify) fn meaning(&self) -> &str {
        match *self {}
    }

    /// Whether the rule says as much now as the one locked.
    pub(in crate::verify) fn holds_to(
        &self,
        _: &Provers,
        _: &str,
        _: &str,
        _: &str,
    ) -> Result<(), String> {
        match *self {}
    }
}

/// Why a rule no sequence breaks is not proved. With the feature `prove`, also why the proof
/// of it falls short.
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
}

impl Unproved {
    /// The lines a report shows, indented.
    pub(in crate::verify) fn lines(&self, indent: &str) -> Vec<String> {
        match self {
            Unproved::NoProof => Vec::new(),
            Unproved::Decision => only_checked(indent, "a decision's rules are", "decision"),
            Unproved::Relation => only_checked(indent, "a relation is", "relation"),
        }
    }
}

/// Each rule a prover reads, and each one it cannot read: none.
pub(in crate::verify) fn readings(
    _: &Provers,
) -> (Vec<(String, Reader)>, BTreeMap<String, String>) {
    (Vec::new(), BTreeMap::new())
}

/// Run every prover: no proofs, no counterexamples, nothing undone.
pub(in crate::verify) fn prove(_: &Provers) -> (Proofs, Vec<Action>, Vec<String>) {
    (Proofs, Vec::new(), Vec::new())
}

/// What of the check the proofs leave undone: nothing.
pub(in crate::verify) fn undone(_: &Provers, _: &Proofs, _: &ModelDef) -> Vec<String> {
    Vec::new()
}

/// Each command a prover found dying: none.
pub(in crate::verify) fn deaths(_: &Proofs) -> Vec<String> {
    Vec::new()
}

/// Whether the proofs prove a rule of an aggregate: no prover was given.
pub(in crate::verify) fn proved(
    _: &Proofs,
    _: &ModelDef,
    _: &AggregateSpec,
    _: &str,
) -> Result<(), Unproved> {
    Err(Unproved::NoProof)
}
