use std::fmt;

use super::Broken;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleKind {
    /// What no state of an aggregate may be.
    Invariant,
    /// What no command may do to an aggregate's state.
    Transition,
    /// True whenever nothing is left to react.
    ModelInvariant,
    /// True once every reaction and scheduled command has run.
    Eventually,
    /// What some sequence of commands must reach.
    Sometimes,
}

impl fmt::Display for RuleKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            RuleKind::Invariant => "invariant",
            RuleKind::Transition => "transition",
            RuleKind::ModelInvariant => "model invariant",
            RuleKind::Eventually => "eventually",
            RuleKind::Sometimes => "sometimes",
        })
    }
}

/// How far a rule is known to hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// No sequence run breaks it.
    Checked,
    /// A sequence breaks it.
    Broken,
    /// No sequence run looked at it: no command reached its aggregate.
    Unseen,
    /// A `sometimes`: a sequence reaches it.
    Reached,
    /// A `sometimes`: no sequence run reaches it.
    Unreached,
}

/// One rule of the model, and how far it is known to hold.
#[derive(Clone, Debug)]
pub struct Rule {
    /// `Account.NeverOverdrawn`, or `Bank.NoTransferLeftPending`.
    pub name: String,
    pub kind: RuleKind,
    pub standing: Standing,
    /// How many states, steps or sequences it was looked at in.
    pub seen: usize,
}

/// What a verification did.
#[derive(Clone, Debug)]
pub struct Report {
    pub rules: Vec<Rule>,
    /// How many sequences were run, short ones and walks.
    pub sequences: usize,
    /// The sequence that breaks a rule, as the steps of a story, when one does.
    pub story: Vec<String>,
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for rule in &self.rules {
            let (mark, standing) = match rule.standing {
                Standing::Checked => ("✓", "checked"),
                Standing::Reached => ("✓", "reached"),
                Standing::Broken => ("✗", "broken"),
                Standing::Unseen => ("?", "unseen"),
                Standing::Unreached => ("✗", "unreached"),
            };
            writeln!(
                f,
                "  {mark} {} ({}): {standing}, looked at {} times",
                rule.name, rule.kind, rule.seen
            )?;
        }
        write!(f, "  {} sequences run", self.sequences)
    }
}

/// A rule is broken, or part of the check was not done.
#[derive(Clone, Debug)]
pub struct NotVerified {
    pub message: String,
    pub report: Report,
}

impl fmt::Display for NotVerified {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for NotVerified {}

/// The report, or how the model is not verified: the rule a sequence breaks,
/// the rules no sequence looked at, and what of the check was left undone.
pub(super) fn conclude(
    rules: Vec<Rule>,
    sequences: usize,
    broken: Option<&Broken>,
    undone: Vec<String>,
) -> Result<Report, NotVerified> {
    let mut message: Vec<String> = Vec::new();
    let mut story: Vec<String> = Vec::new();
    if let Some(found) = broken {
        let kind = rules
            .iter()
            .find(|rule| rule.name == found.rule)
            .map_or(String::new(), |rule| format!(" ({})", rule.kind));
        message.push(format!("{}{kind} is broken: {}", found.rule, found.detail));
        message.push("  The sequence that breaks it, as a story:".to_string());
        message.push("    story.scenario()".to_string());
        message.extend(found.trace.iter().map(|line| format!("        {line}")));
        story.clone_from(&found.trace);
    } else if undone.is_empty() {
        for rule in &rules {
            match rule.standing {
                Standing::Unreached => message.push(format!(
                    "{} (sometimes) is never reached: no sequence run gets there",
                    rule.name
                )),
                Standing::Unseen => message.push(format!(
                    "{} ({}) was never looked at: no command given reaches its aggregate",
                    rule.name, rule.kind
                )),
                _ => {}
            }
        }
    }
    message.extend(undone);
    let report = Report {
        rules,
        sequences,
        story,
    };
    if message.is_empty() {
        Ok(report)
    } else {
        message.push(String::new());
        message.push(report.to_string());
        Err(NotVerified {
            message: message.join("\n"),
            report,
        })
    }
}
