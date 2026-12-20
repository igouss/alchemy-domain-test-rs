//! A story's `holds_rule` steps: each rule they name, held as `Verify` holds it, at each commit
//! and after each step that leaves nothing to react, and where it first broke.

use crate::model::ModelRule;
use crate::story::{Fail, ModelStep, Step, StepFailed};
use crate::verify::{RuleId, RuleKind};
use std::collections::HashMap;

use super::StoryRun;

enum RuleState {
    Holding,
    Broken { step: usize, detail: String },
}

/// The rules a story's steps hold, and after which step and how each first broke.
pub(in crate::story) struct Held {
    rules: HashMap<RuleId, RuleState>,
}

impl Held {
    pub(super) fn of(steps: &[Step]) -> Held {
        let rules = (steps.iter())
            .filter_map(|step| match step {
                Step::Model(ModelStep::HoldsRule { rule }) => {
                    Some((rule.clone(), RuleState::Holding))
                }
                _ => None,
            })
            .collect();
        Held { rules }
    }

    pub(in crate::story) fn any(steps: &[Step]) -> bool {
        steps.iter().any(|step| matches!(step, Step::Model(ModelStep::HoldsRule { .. })))
    }

    fn broke(&mut self, rule: &RuleId, step: usize, detail: String) {
        if let Some(state @ RuleState::Holding) = self.rules.get_mut(rule) {
            *state = RuleState::Broken { step, detail };
        }
    }
}

impl StoryRun<'_, '_> {
    /// As the step ends: keep the first break of each rule the story holds.
    pub(super) fn hold_rules(&mut self) {
        if self.held.rules.is_empty() {
            return;
        }
        let mut inner = self.rt.state_mut();
        for violation in inner.violations.drain(..) {
            self.held.broke(&violation.rule, self.step, violation.detail);
        }
        if !inner.quiet() {
            return;
        }
        let model = self.model();
        let now = self.rt.now();
        let kinds = [RuleKind::ModelInvariant, RuleKind::Relation];
        for rule in kinds.iter().flat_map(|kind| model.rules(*kind)) {
            let Some(state @ RuleState::Holding) = self.held.rules.get_mut(&rule.id) else {
                continue;
            };
            match rule.holds_in(model, &inner, now) {
                Ok(true) => {}
                Ok(false) => {
                    *state =
                        RuleState::Broken { step: self.step, detail: rule.unheld().to_string() };
                }
                Err(misread) => {
                    *state = RuleState::Broken { step: self.step, detail: misread.to_string() };
                }
            }
        }
    }

    pub(super) fn holds_rule(&self, rule: &RuleId, fail: impl Fail) -> Result<(), StepFailed> {
        let model = self.model();
        let Some((_, kind, _)) = model.written().find(|(id, ..)| *id == rule) else {
            return Err(fail(format!("{rule}: the model has no rule of that name")));
        };
        let title = format!("{rule} ({kind})");
        if let Some(eventually) = model.rules(RuleKind::Eventually).find(|own| own.id == *rule) {
            return self.eventually(eventually, &title, fail);
        }
        match (kind, self.held.rules.get(rule)) {
            (RuleKind::Sometimes, _) => Err(fail(format!("{title} is reached, not held"))),
            (_, Some(RuleState::Broken { step, detail })) => {
                Err(fail(format!("{title} is broken after step {step}: {detail}")))
            }
            (_, Some(RuleState::Holding) | None) => Ok(()),
        }
    }

    fn eventually(&self, rule: &ModelRule, title: &str, fail: impl Fail) -> Result<(), StepFailed> {
        let inner = self.rt.state();
        let held = "is held once everything has run";
        if !inner.calls.is_empty() {
            return Err(fail(format!("{title} {held}, and a call waits for its answer")));
        }
        if let Some(due) = inner.next_due() {
            return Err(fail(format!("{title} {held}, and work is still scheduled at {due}")));
        }
        match rule.holds_in(self.model(), &inner, self.rt.now()) {
            Ok(true) => Ok(()),
            Ok(false) => Err(fail(format!("{title} is broken: {}", rule.unheld()))),
            Err(misread) => Err(fail(misread.to_string())),
        }
    }
}
