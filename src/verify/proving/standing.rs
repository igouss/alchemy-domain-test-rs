//! Whether a proof proves a rule of an aggregate, and why not.

use super::Proofs;
use crate::dynamic::AggregateSpec;
use crate::model::ModelDef;
use crate::prove::{Proof, ProofKind, Row};
use crate::verify::Unproved;

pub(in crate::verify) fn proved(
    proofs: &Proofs,
    model: &ModelDef,
    aggregate: &AggregateSpec,
    rule: &str,
) -> Result<(), Unproved> {
    let proof = proofs.0.iter().find(|proof| aggregate.ty == Some(proof.ty));
    let Some((proof, proved)) =
        proof.and_then(|proof| Some((proof, proof.rules.iter().find(|r| rule == r.name)?)))
    else {
        return Err(Unproved::NoProof);
    };
    let failing = |rows: &[Row]| rows.iter().find(|row| !row.verdict.is_proved()).cloned();
    let unproved = failing(&proved.commands)
        .map(|row| Unproved::Verdict { command: row.command, verdict: row.verdict })
        .or_else(|| {
            (proved.kind == ProofKind::Invariant { initially: false })
                .then_some(Unproved::Initially)
        })
        .or_else(|| {
            failing(&proof.fits.commands)
                .map(|row| Unproved::Leaves { command: row.command, verdict: row.verdict })
        })
        .or_else(|| (!proof.fits.initial).then_some(Unproved::StartsOutside))
        .or_else(|| read_by_decision(model, proof));
    unproved.map_or(Ok(()), Err)
}

fn read_by_decision(model: &ModelDef, proof: &Proof) -> Option<Unproved> {
    model.decisions.iter().find_map(|decision| {
        (decision.aggregates.iter().any(|(aggregate, _)| *aggregate == proof.aggregate)).then(
            || Unproved::ReadByDecision {
                aggregate: proof.aggregate,
                decision: decision.command.to_string(),
            },
        )
    })
}
