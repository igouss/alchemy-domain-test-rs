//! What a driver verification did: each property it looked for, how far it holds, and the
//! shortest sequence found that breaks it, as a story.

use crate::driver::Driver;
use crate::story::Story;

use super::super::report::{Ran, Searched, many};
use super::super::search::{Bounds, Found, Tally};
use super::super::{Breach, Report, Rule, RuleId, RuleKind, Standing};
use super::runs::DriverRuns;

/// What a driver verification looks for: an invariant given, by its name, or what the system
/// keeps (it never dies; with a reference, it conforms and the reference never dies).
pub(super) type Property = (Option<RuleId>, RuleKind);

/// What a search did: each property, with the breach kept for it.
pub(super) fn report<D: Driver, R: Driver>(
    properties: &[Property],
    mut tally: Tally<DriverRuns<'_, D, R>>,
    bounds: &Bounds,
) -> Report {
    let rules = (properties.iter().enumerate())
        .map(|(index, (id, kind))| {
            let seen = tally.looked.get(&index).copied().unwrap_or(0);
            let breach = tally.kept.remove(&index).map(|(finding, found)| {
                let story = Story::of(finding.shown.story);
                Breach::driver(finding.detail, finding.length, found, finding.shown.answered, story)
            });
            let standing = match (&breach, seen) {
                (Some(_), _) => Standing::Broken,
                (None, 0) => Standing::Unseen,
                (None, _) => Standing::Checked,
            };
            Rule { id: id.clone(), kind: *kind, standing, seen, breach, unproved: None }
        })
        .collect();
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

/// How the system is not verified, one line each: each property a sequence
/// breaks, with its story, then what of the check was left undone.
pub(super) fn failures(report: &Report, undone: Vec<String>) -> Vec<String> {
    (report.rules().iter()).flat_map(breached).chain(undone).collect()
}

/// A property broken, and the story that breaks it, as a failure says it.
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
    let story = breach.story().map(ToString::to_string).unwrap_or_default();
    lines.extend(story.lines().map(|line| format!("    {line}")));
    lines
}
