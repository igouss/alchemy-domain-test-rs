//! Each rule's standing in the report: what the provers proved, what the
//! search checked or broke, and what is required to be proved.

use crate::dynamic::{AggregateSpec, CommandSpec};
use crate::runtime::Moment;
use crate::story::START;
use std::any::TypeId;

use super::prover::{Gap, Proof, Proven, Row, RuleProof, Unproved};
use super::run::{Looked, ModelRuns};
use super::search::Tally;
use super::trace::steps;
use super::{Rule, RuleId, RuleKind, Standing, Verify};

impl Verify {
    /// Run every prover. Each command a counterexample sends joins the
    /// commands a sequence is made of: from a state a sequence reaches, the
    /// rule it breaks is broken there, with a story.
    pub(super) fn proofs(&mut self, undone: &mut Vec<String>) -> Vec<Proof> {
        let mut proofs: Vec<Proof> = Vec::new();
        for prover in &self.of.provers {
            let Proven {
                proof,
                counterexamples,
            } = prover.prove();
            if proofs
                .iter()
                .any(|other| other.aggregate == proof.aggregate)
            {
                undone.push(format!(
                    "{} is proved by more than one prover: give Verify one for each aggregate",
                    proof.aggregate
                ));
            }
            for mut action in counterexamples {
                // The search's clock starts at START and only moves forward:
                // a time before it is one it never sends at.
                if action.at.is_some_and(|at| Moment::of(at) < START) {
                    action.at = None;
                }
                if !self.actions.is_empty() && !self.actions.contains(&action) {
                    self.actions.push(action);
                }
            }
            proofs.push(proof);
        }
        proofs
    }

    /// Every rule of the model, and how far the sequences run and the proofs show it to hold.
    pub(super) fn rules(&self, tally: &Tally<ModelRuns<'_>>, proofs: &[Proof]) -> Vec<Rule> {
        let model = &self.of.config.model.0;
        let mut rules: Vec<Rule> = Vec::new();
        let looked = |at: Looked| tally.looked.get(&at).copied().unwrap_or(0);
        let standing = |id: &RuleId, seen: usize| {
            if tally.kept.contains_key(id) {
                Standing::Broken
            } else if seen == 0 {
                Standing::Unseen
            } else {
                Standing::Checked
            }
        };
        let story = |id: &RuleId| tally.kept.get(id).map(|(broken, _)| steps(&broken.shown));
        for aggregate in &model.aggregates {
            let proof = proofs
                .iter()
                .find(|proof| aggregate.name == proof.aggregate);
            let kinds = aggregate
                .invariants
                .iter()
                .map(|rule| (&rule.name, &rule.id, RuleKind::Invariant))
                .chain(
                    aggregate
                        .transitions
                        .iter()
                        .map(|rule| (&rule.name, &rule.id, RuleKind::Transition)),
                );
            for (rule, id, kind) in kinds {
                let seen = looked(Looked::Held(id.clone()));
                let searched = standing(id, seen);
                let unproved = self.unproved(aggregate, proof, rule);
                let (standing, unproved) = match (searched, unproved) {
                    (Standing::Broken, _) => (Standing::Broken, None),
                    (_, None) => (Standing::Proved, None),
                    (searched, unproved) => (searched, unproved),
                };
                rules.push(Rule {
                    id: id.clone(),
                    kind,
                    standing,
                    seen,
                    story: story(id),
                    unproved,
                });
            }
        }
        for decision in &model.decisions {
            for rule in &decision.transitions {
                let seen = looked(Looked::Held(rule.id.clone()));
                rules.push(Rule {
                    id: rule.id.clone(),
                    kind: RuleKind::DecisionTransition,
                    standing: standing(&rule.id, seen),
                    seen,
                    story: story(&rule.id),
                    unproved: Some(Unproved::Decision),
                });
            }
        }
        for kind in [
            RuleKind::ModelInvariant,
            RuleKind::Relation,
            RuleKind::Eventually,
        ] {
            for rule in model.rules(kind) {
                let id = rule.id.clone();
                let seen = looked(Looked::Held(id.clone()));
                rules.push(Rule {
                    standing: standing(&id, seen),
                    story: story(&id),
                    id,
                    kind,
                    seen,
                    // A relation is about a few instances, so upstream proves it.
                    unproved: (kind == RuleKind::Relation).then_some(Unproved::Relation),
                });
            }
        }
        for rule in model.rules(RuleKind::Sometimes) {
            let id = rule.id.clone();
            let seen = looked(Looked::Reached(id.clone()));
            rules.push(Rule {
                standing: if seen > 0 {
                    Standing::Reached
                } else {
                    Standing::Unreached
                },
                id,
                kind: RuleKind::Sometimes,
                seen,
                story: None,
                unproved: None,
            });
        }
        rules
    }

    /// Why a rule of an aggregate is not proved, if it is not: no proof, a
    /// command the proof fails on, the initial state, a command that may
    /// leave a state its type allows, or the proof not covering the model.
    fn unproved(
        &self,
        aggregate: &AggregateSpec,
        proof: Option<&Proof>,
        rule: &str,
    ) -> Option<Unproved> {
        let Some((proof, proved)) =
            proof.and_then(|proof| Some((proof, proof.rules.iter().find(|r| rule == r.name)?)))
        else {
            return Some(Unproved::NoProof);
        };
        let failing = |rows: &[Row]| rows.iter().find(|row| !row.verdict.is_proved()).cloned();
        failing(&proved.commands)
            .map(|row| Unproved::Verdict {
                command: row.command,
                verdict: row.verdict,
            })
            .or_else(|| (proved.initial == Some(false)).then_some(Unproved::Initially))
            .or_else(|| {
                failing(&proof.fits.commands).map(|row| Unproved::Leaves {
                    command: row.command,
                    verdict: row.verdict,
                })
            })
            .or_else(|| (!proof.fits.initial).then_some(Unproved::StartsOutside))
            .or_else(|| {
                self.uncovered(aggregate, proof, proved)
                    .map(Unproved::NotCovered)
            })
    }

    /// How a proof of a rule of an aggregate falls short of the model: a
    /// command the aggregate lists that the proof leaves out (it has no
    /// proof of the command, or no row of it in the rule), a decision of the
    /// model that reads the aggregate, or a service `Verify` provides that
    /// the proof takes as absent. Commands are matched by their type.
    fn uncovered(&self, aggregate: &AggregateSpec, proof: &Proof, rule: &RuleProof) -> Option<Gap> {
        let model = &self.of.config.model.0;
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
                            decision: decision.name.to_string(),
                        })
                })
            })
            .or_else(|| {
                (self.of.provided.iter())
                    .find(|provided| !proof.contexts.iter().any(|varied| varied.id == provided.id))
                    .map(|provided| Gap::Service {
                        service: provided.name,
                    })
            })
    }
}

/// Each rule that is required to be proved and is not, as a part of the check left undone.
pub(super) fn required(rules: &[Rule], ids: &[RuleId]) -> Vec<String> {
    ids.iter()
        .filter_map(|name| match rules.iter().find(|rule| rule.id == *name) {
            None => Some(format!(
                "{name} is required to be proved, and the model has no rule of that name"
            )),
            Some(rule) => match rule.standing {
                Standing::Proved | Standing::Broken => None,
                Standing::Checked => Some(format!(
                    "{name} is required to be proved, and is only checked"
                )),
                _ => Some(format!(
                    "{name} is required to be proved, and is not looked at"
                )),
            },
        })
        .collect()
}
