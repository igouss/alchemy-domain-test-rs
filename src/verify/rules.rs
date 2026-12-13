//! Each rule's standing in a model's report: what the provers proved, what the search checked or
//! broke, and what is required to be proved; and how the model is not verified.

use crate::runtime::Moment;
use crate::story::START;

use super::proving::{self, Proofs};
use super::report::broken;
use super::run::{Looked, ModelRuns};
use super::search::{Found, Tally};
use super::trace::{Stopped, steps};
use super::{Breach, Report, Rule, RuleId, RuleKind, Standing, Unproved};
use crate::Verify;

impl Verify {
    /// Run every prover. Each command a counterexample sends joins the
    /// commands a sequence is made of: from a state a sequence reaches, the
    /// rule it breaks is broken there, with a story.
    pub(super) fn proofs(&mut self, undone: &mut Vec<String>) -> Proofs {
        let (proofs, counterexamples, unproved) = proving::prove(&self.of.provers);
        undone.extend(unproved);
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
        proofs
    }

    /// Every rule of the model, and how far the sequences run and the proofs show it to hold.
    pub(super) fn rules(&self, tally: &Tally<ModelRuns<'_>>, proofs: &Proofs) -> Vec<Rule> {
        let model = &self.of.config.model.0;
        let mut rules: Vec<Rule> = Vec::new();
        let looked = |at: Looked| tally.looked.get(&at).copied().unwrap_or(0);
        let breach = |id: &RuleId| {
            tally.kept.get(id).map(|(broken, found)| {
                let commands = super::trace::commands(&broken.shown);
                Breach::model(broken.detail.clone(), commands, *found, steps(&broken.shown))
            })
        };
        let rule = |id: &RuleId, kind, seen, unproved| {
            let breach = breach(id);
            let standing = match (&breach, seen) {
                (Some(_), _) => Standing::Broken,
                (None, 0) => Standing::Unseen,
                (None, _) => Standing::Checked,
            };
            Rule { id: Some(id.clone()), kind, standing, seen, breach, unproved }
        };
        for aggregate in &model.aggregates {
            let kinds = (aggregate.invariants.iter())
                .map(|rule| (&rule.name, &rule.id, RuleKind::Invariant))
                .chain(
                    (aggregate.transitions.iter())
                        .map(|rule| (rule.id.rule(), &rule.id, RuleKind::Transition)),
                );
            for (name, id, kind) in kinds {
                let seen = looked(Looked::Held(id.clone()));
                let mut held = rule(id, kind, seen, None);
                match proving::proved(proofs, model, aggregate, name) {
                    _ if held.standing == Standing::Broken => {}
                    Ok(()) => held.standing = Standing::Proved,
                    Err(unproved) => held.unproved = Some(unproved),
                }
                rules.push(held);
            }
        }
        for decision in &model.decisions {
            for transition in &decision.transitions {
                let seen = looked(Looked::Held(transition.id.clone()));
                let kind = RuleKind::DecisionTransition;
                rules.push(rule(&transition.id, kind, seen, Some(Unproved::Decision)));
            }
        }
        for kind in [RuleKind::ModelInvariant, RuleKind::Relation, RuleKind::Eventually] {
            for held in model.rules(kind) {
                let seen = looked(Looked::Held(held.id.clone()));
                // A relation is about a few instances, so upstream proves it.
                let unproved = (kind == RuleKind::Relation).then_some(Unproved::Relation);
                rules.push(rule(&held.id, kind, seen, unproved));
            }
        }
        for sometimes in model.rules(RuleKind::Sometimes) {
            let seen = looked(Looked::Reached(sometimes.id.clone()));
            rules.push(Rule {
                id: Some(sometimes.id.clone()),
                kind: RuleKind::Sometimes,
                standing: if seen > 0 { Standing::Reached } else { Standing::Unreached },
                seen,
                breach: None,
                unproved: None,
            });
        }
        rules
    }
}

/// What every model keeps, broken by a sequence that stopped the search: every sequence run
/// was held to it.
pub(super) fn stopped(stop: Stopped, walk: Option<usize>, sequences: usize) -> Rule {
    let Stopped { kind, detail, steps, commands } = stop;
    let found = walk.map_or(Found::Searched, |walk| Found::Walk { walk, commands });
    Rule {
        id: None,
        kind,
        standing: Standing::Broken,
        seen: sequences,
        breach: Some(Breach::model(detail, commands, found, steps)),
        unproved: None,
    }
}

/// Each rule that is required to be proved and is not, as a part of the check left undone.
pub(super) fn required(rules: &[Rule], ids: &[RuleId]) -> Vec<String> {
    ids.iter()
        .filter_map(|name| match rules.iter().find(|rule| rule.id.as_ref() == Some(name)) {
            None => Some(format!(
                "{name} is required to be proved, and the model has no rule of that name"
            )),
            Some(rule) => match rule.standing {
                Standing::Proved | Standing::Broken => None,
                Standing::Checked => {
                    Some(format!("{name} is required to be proved, and is only checked"))
                }
                _ => Some(format!("{name} is required to be proved, and is not looked at")),
            },
        })
        .collect()
}

/// How the model is not verified, one line each: each rule a sequence
/// breaks, what every model keeps that one broke, the rules no sequence
/// looked at, and what of the check was left undone.
pub(super) fn failures(report: &Report, undone: Vec<String>) -> Vec<String> {
    let mut message: Vec<String> = report.rules.iter().flat_map(broken).collect();
    if let Some(stopped) = &report.stopped {
        message.extend(broken(stopped));
    } else if undone.is_empty() {
        for rule in &report.rules {
            match rule.standing {
                Standing::Unreached => message
                    .push(format!("{} is never reached: no sequence run gets there", rule.title())),
                Standing::Unseen => message.push(format!(
                    "{} was never looked at: no command given reaches its {}",
                    rule.title(),
                    match rule.kind {
                        RuleKind::Transition => "aggregate, or none recorded an event",
                        RuleKind::DecisionTransition => "decision, or none recorded an event",
                        _ => "aggregate",
                    }
                )),
                _ => {}
            }
        }
    }
    message.extend(undone);
    message
}
