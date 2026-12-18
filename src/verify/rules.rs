//! Each rule's standing in a model's report: what the search checked or broke,
//! and how the model is not verified.

use crate::story::ScriptStep;

use super::report::broken;
use super::run::{Looked, ModelRuns};
use super::search::{Found, Tally};
use super::trace::{Stopped, steps};
use super::{Breach, Report, Rule, RuleId, RuleKind, Standing};
use crate::Verify;

impl Verify {
    pub(super) fn rules(&self, tally: &Tally<ModelRuns<'_>>) -> Vec<Rule> {
        let model = &self.of.config.model.0;
        let mut rules: Vec<Rule> = Vec::new();
        let looked = |at: Looked| tally.looked.get(&at).copied().unwrap_or(0);
        let breach = |id: &RuleId| {
            tally.kept.get(id).map(|(broken, found)| {
                let commands = super::trace::commands(&broken.shown);
                let mut steps = steps(&broken.shown);
                steps.extend(id.owner().map(|owner| ScriptStep::HoldsRule {
                    owner: owner.to_string(),
                    rule: id.rule().to_string(),
                }));
                Breach::model(broken.detail.clone(), commands, *found, steps)
                    .out_of_order(broken.out_of_order)
            })
        };
        let rule = |id: &RuleId, kind, seen| {
            let breach = breach(id);
            let standing = match (&breach, seen) {
                (Some(_), _) => Standing::Broken,
                (None, 0) => Standing::Unseen,
                (None, _) => Standing::Checked,
            };
            Rule { id: Some(id.clone()), kind, standing, seen, breach }
        };
        for aggregate in &model.aggregates {
            let kinds = (aggregate.invariants.iter())
                .map(|rule| (&rule.id, RuleKind::Invariant))
                .chain((aggregate.transitions.iter()).map(|rule| (&rule.id, RuleKind::Transition)));
            for (id, kind) in kinds {
                let seen = looked(Looked::Held(id.clone()));
                rules.push(rule(id, kind, seen));
            }
        }
        for decision in &model.decisions {
            for transition in &decision.transitions {
                let seen = looked(Looked::Held(transition.id.clone()));
                rules.push(rule(&transition.id, RuleKind::DecisionTransition, seen));
            }
        }
        for kind in [RuleKind::ModelInvariant, RuleKind::Relation, RuleKind::Eventually] {
            for held in model.rules(kind) {
                let seen = looked(Looked::Held(held.id.clone()));
                rules.push(rule(&held.id, kind, seen));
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
            });
        }
        rules
    }
}

/// What every model keeps, broken by a sequence that stopped the search: every sequence run
/// was held to it.
pub(super) fn stopped(
    stop: Stopped,
    walk: Option<usize>,
    out_of_order: bool,
    sequences: usize,
) -> Rule {
    let Stopped { kind, detail, steps, commands } = stop;
    let found = walk.map_or(Found::Searched, |walk| Found::Walk { walk, commands });
    Rule {
        id: None,
        kind,
        standing: Standing::Broken,
        seen: sequences,
        breach: Some(Breach::model(detail, commands, found, steps).out_of_order(out_of_order)),
    }
}

fn broken_messages(report: &Report) -> Vec<String> {
    let mut message: Vec<String> = report.rules.iter().flat_map(broken).collect();
    if let Some(stopped) = &report.stopped {
        message.extend(broken(stopped));
    }
    message
}

pub(super) fn trace_failures(report: &Report, undone: Vec<String>) -> Vec<String> {
    let mut message = broken_messages(report);
    message.extend(undone);
    message
}

pub(super) fn failures(report: &Report, undone: Vec<String>) -> Vec<String> {
    let mut message = broken_messages(report);
    if report.stopped.is_none() && undone.is_empty() {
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
