//! What `Verify` does without the feature `prove`: no prover is given, so no rule is proved,
//! and a lock keeps each rule as it is written only.

use super::{Action, Unproved};
use crate::dynamic::AggregateSpec;
use crate::model::ModelDef;
use std::collections::BTreeMap;
use std::fmt;

/// The provers a verification is given: none, without the feature.
pub(in crate::verify) struct Provers;

impl Provers {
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
    pub(in crate::verify) fn meaning(&self) -> &str {
        match *self {}
    }

    pub(in crate::verify) fn holds_to(
        &self,
        _: &Provers,
        _: &str,
        _: &str,
        _: &str,
    ) -> Result<(), Fallen> {
        match *self {}
    }
}

/// How a rule a prover reads falls short of its locked meaning: none is read, without the feature.
pub(in crate::verify) enum Fallen {}

impl fmt::Display for Fallen {
    fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {}
    }
}

pub(in crate::verify) fn said(unproved: &Unproved, _: &str) -> Vec<String> {
    match unproved {
        Unproved::NoProof
        | Unproved::Decision
        | Unproved::Relation
        | Unproved::Initially
        | Unproved::StartsOutside => Vec::new(),
    }
}

pub(in crate::verify) fn readings(
    _: &Provers,
    _: &ModelDef,
) -> (Vec<(String, Reader)>, BTreeMap<String, String>) {
    (Vec::new(), BTreeMap::new())
}

pub(in crate::verify) fn prove(_: &Provers) -> (Proofs, Vec<Action>, Vec<String>) {
    (Proofs, Vec::new(), Vec::new())
}

pub(in crate::verify) fn undone(_: &Provers, _: &Proofs, _: &ModelDef) -> Vec<String> {
    Vec::new()
}

pub(in crate::verify) fn deaths(_: &Proofs) -> Vec<String> {
    Vec::new()
}

pub(in crate::verify) fn proved(
    _: &Proofs,
    _: &ModelDef,
    _: &AggregateSpec,
    _: &str,
) -> Result<(), Unproved> {
    Err(Unproved::NoProof)
}
