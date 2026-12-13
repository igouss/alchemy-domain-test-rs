//! Whether a proof proves a rule of an aggregate, and why not.

use super::Proofs;
use crate::dynamic::{AggregateSpec, CommandSpec};
use crate::model::ModelDef;
use crate::prove::{Gap, Proof, Row, RuleProof};
use crate::verify::Unproved;
use std::any::TypeId;

/// Whether the proofs prove a rule of an aggregate of the model, and why not: no proof, a
/// command the proof fails on, the initial state, a command that may leave a state its type
/// allows, or the proof not covering the model.
pub(in crate::verify) fn proved(
    proofs: &Proofs,
    model: &ModelDef,
    aggregate: &AggregateSpec,
    rule: &str,
) -> Result<(), Unproved> {
    let proof = proofs.0.iter().find(|proof| aggregate.name == proof.aggregate);
    let Some((proof, proved)) =
        proof.and_then(|proof| Some((proof, proof.rules.iter().find(|r| rule == r.name)?)))
    else {
        return Err(Unproved::NoProof);
    };
    let failing = |rows: &[Row]| rows.iter().find(|row| !row.verdict.is_proved()).cloned();
    let unproved = failing(&proved.commands)
        .map(|row| Unproved::Verdict { command: row.command, verdict: row.verdict })
        .or_else(|| (proved.initial == Some(false)).then_some(Unproved::Initially))
        .or_else(|| {
            failing(&proof.fits.commands)
                .map(|row| Unproved::Leaves { command: row.command, verdict: row.verdict })
        })
        .or_else(|| (!proof.fits.initial).then_some(Unproved::StartsOutside))
        .or_else(|| uncovered(model, aggregate, proof, proved).map(Unproved::NotCovered));
    unproved.map_or(Ok(()), Err)
}

/// How a proof of a rule of an aggregate falls short of the model: a
/// command the aggregate lists that the proof leaves out (it has no
/// proof of the command, or no row of it in the rule), or a decision of
/// the model that reads the aggregate. Commands are matched by their type.
fn uncovered(
    model: &ModelDef,
    aggregate: &AggregateSpec,
    proof: &Proof,
    rule: &RuleProof,
) -> Option<Gap> {
    let left_out = |command: &&CommandSpec| {
        let covers = |id: TypeId| command.ty == Some(id);
        !proof.commands.iter().any(|proved| covers(proved.id))
            || !rule.commands.iter().any(|row| covers(row.id))
    };
    aggregate
        .commands
        .iter()
        .find(left_out)
        .map(|command| Gap::Command {
            aggregate: proof.aggregate,
            command: command.name.to_string(),
        })
        .or_else(|| {
            model.decisions.iter().find_map(|decision| {
                decision
                    .aggregates
                    .iter()
                    .any(|(aggregate, _)| *aggregate == proof.aggregate)
                    .then_some(Gap::Decision {
                        aggregate: proof.aggregate,
                        decision: decision.command.to_string(),
                    })
            })
        })
}
