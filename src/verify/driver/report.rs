//! What a driver verification did: each property it looked for, how far it holds, and the
//! shortest sequence found that breaks it, as a story.

use crate::driver::Driver;
use crate::story::story_lines;

use super::super::report::{Ran, Searched, many};
use super::super::search::{Bounds, Found, Tally};
use super::super::{Breach, BuiltinRule, NamedRuleKind, Report, Rule, RuleId, RuleKind};
use super::Claim;
use super::runs::{DriverProperty, DriverRuns, Shown};

pub(super) fn report<D: Driver, R: Driver>(
    invariants: &[Claim],
    has_reference: bool,
    mut tally: Tally<DriverRuns<'_, D, R>>,
    bounds: &Bounds,
) -> Report {
    let mut take_breach = |property: DriverProperty| {
        tally.kept.remove(&property).map(|(finding, found)| {
            let (steps, answered) = match finding.shown {
                Shown::Story(steps) => (steps, None),
                Shown::Diverged { steps, answered } => (steps, Some(answered)),
            };
            Breach::driver(finding.detail, finding.length, found, answered, steps)
        })
    };
    let mut rules = Vec::with_capacity(invariants.len() + if has_reference { 3 } else { 1 });
    for (index, claim) in invariants.iter().enumerate() {
        let property = DriverProperty::Invariant(index);
        let seen = tally.looked.get(&property).copied().unwrap_or(0);
        rules.push(Rule::named(
            RuleId::unowned(claim.name.clone()),
            NamedRuleKind::Invariant,
            seen,
            take_breach(property),
        ));
    }
    let builtins: &[(DriverProperty, BuiltinRule)] = if has_reference {
        &[
            (DriverProperty::SystemNeverDies, BuiltinRule::SystemNeverDies),
            (DriverProperty::Conforms, BuiltinRule::Conforms),
            (DriverProperty::ReferenceNeverDies, BuiltinRule::ReferenceNeverDies),
        ]
    } else {
        &[(DriverProperty::SystemNeverDies, BuiltinRule::SystemNeverDies)]
    };
    for &(property, builtin) in builtins {
        let seen = tally.looked.get(&property).copied().unwrap_or(0);
        rules.push(Rule::builtin(builtin, seen, take_breach(property)));
    }
    Report {
        rules,
        sequences: tally.sequences,
        stopped: None,
        ran: Ran::Driver(Searched {
            depth: tally.searched,
            walks: tally.walks,
            walk_length: bounds.walk_length,
            seed: bounds.seed,
            shrinks: tally.shrinks,
        }),
    }
}

pub(super) fn failures(report: &Report, undone: Vec<String>) -> Vec<String> {
    (report.rules().iter()).flat_map(breached).chain(undone).collect()
}

fn breached(rule: &Rule) -> Vec<String> {
    let Some(breach) = rule.breach() else { return Vec::new() };
    let mut lines = vec![format!("{} is broken: {}", rule.title(), breach.detail())];
    if let Some(answered) = breach.answered() {
        lines.push(format!("    the system    {}", answered.system()));
        lines.push(format!("    the reference {}", answered.reference()));
    }
    let how = match breach.found() {
        Found::Searched if breach.commands() == 0 => "on a fresh session".to_string(),
        Found::Searched => "every shorter sequence was run".to_string(),
        Found::Walk { walk, commands } => {
            format!("shrunk from the {commands} after which walk {walk} broke it")
        }
    };
    let whose = match rule.kind() {
        RuleKind::Conforms => ", asserting what the reference answers",
        _ => "",
    };
    lines.push(format!(
        "  The shortest sequence found that breaks it ({}: {how}), as a story{whose}:",
        many(breach.commands(), "command")
    ));
    lines.extend(story_lines(breach.sequence().steps(), "    "));
    lines
}
