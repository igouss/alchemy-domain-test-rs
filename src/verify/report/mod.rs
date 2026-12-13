//! What a verification did: each rule it held the model or the system to, how far each holds,
//! and the shortest sequence found that breaks it.

mod rule;

pub use rule::{Answered, Breach, Rule, RuleKind, Standing};

use super::RuleId;
use super::proving::{Proofs, deaths};
use crate::story::story_lines;
use std::fmt;

/// What a verification did, of a model ([`Verify::new`](super::Verify::new)) or of a system
/// behind a driver ([`Verify::driver`](super::Verify::driver)). A driver's breaches hold the
/// story that breaks each property, whose values are shared, so it stays on the thread it ran
/// on:
///
/// ```compile_fail,E0277
/// fn sent<T: Send>() {}
/// sent::<alchemy_domain_test::verify::Report>();
/// ```
#[derive(Clone, Debug)]
pub struct Report {
    pub(super) rules: Vec<Rule>,
    pub(super) sequences: usize,
    pub(super) stopped: Option<Rule>,
    pub(super) ran: Ran,
}

/// What only one kind of verification says.
#[derive(Clone, Debug)]
pub(super) enum Ran {
    /// A model's: what each prover said, and how the lock held.
    Model { proofs: Proofs, relocked: Vec<String>, unread: Vec<String> },
    /// A driver's: how far the search went.
    Driver(Searched),
}

/// How far a driver's search went.
#[derive(Clone, Debug)]
pub(super) struct Searched {
    /// The longest length every sequence of which was run.
    pub(super) depth: usize,
    pub(super) walks: usize,
    pub(super) walk_length: usize,
    pub(super) seed: u64,
    /// How many more sequences were run to shrink what a walk found.
    pub(super) shrinks: usize,
}

impl Report {
    /// Every rule, and how far each is known to hold. A model's: its aggregates', decisions'
    /// and own rules. A driver's, in order: the invariants as given, the system never dies,
    /// and with a reference, it conforms and the reference never dies.
    #[must_use]
    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }

    /// The rule of that id.
    #[must_use]
    pub fn rule(&self, id: &RuleId) -> Option<&Rule> {
        self.rules.iter().find(|rule| rule.id.as_ref() == Some(id))
    }

    /// How many sequences were run: short ones and walks.
    #[must_use]
    pub fn sequences(&self) -> usize {
        self.sequences
    }

    /// What every model keeps, broken by a sequence: the search stopped there.
    #[must_use]
    pub fn stopped(&self) -> Option<&Rule> {
        self.stopped.as_ref()
    }

    /// With [`LockMode::Update`](super::LockMode::Update): each rule the lock no longer held the
    /// code to, locked again as it is.
    #[must_use]
    pub fn relocked(&self) -> &[String] {
        match &self.ran {
            Ran::Model { relocked, .. } => relocked,
            Ran::Driver(_) => &[],
        }
    }

    /// The rules of a lock a prover cannot read, kept as they are written only: each with why.
    #[must_use]
    pub fn unread(&self) -> &[String] {
        match &self.ran {
            Ran::Model { unread, .. } => unread,
            Ran::Driver(_) => &[],
        }
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.ran {
            Ran::Model { proofs, relocked, unread } => {
                for rule in &self.rules {
                    let (mark, standing) = rule.standing.shown();
                    let (title, seen) = (rule.title(), rule.seen);
                    writeln!(f, "  {mark} {title}: {standing}, looked at {seen} times")?;
                    if let Some(unproved) = &rule.unproved {
                        for line in unproved.lines("      ") {
                            writeln!(f, "{line}")?;
                        }
                    }
                }
                for line in deaths(proofs) {
                    writeln!(f, "{line}")?;
                }
                if !relocked.is_empty() {
                    writeln!(f, "  Relocked with UPDATE_VERIFY_LOCK=1")?;
                    for line in relocked {
                        writeln!(f, "    ! {line}")?;
                    }
                }
                if !unread.is_empty() {
                    writeln!(
                        f,
                        "Locked as written only, as the prover cannot read what they mean:"
                    )?;
                    for line in unread {
                        writeln!(f, "  {line}")?;
                    }
                }
                write!(f, "  {} sequences run", self.sequences)
            }
            Ran::Driver(searched) => {
                for rule in &self.rules {
                    let (mark, standing) = rule.standing.shown();
                    let (title, seen) = (rule.title(), many(rule.seen, "time"));
                    writeln!(f, "  {mark} {title}: {standing}, looked at {seen}")?;
                }
                let depth = match searched.depth {
                    0 => "no length of sequence run in full".to_string(),
                    depth => format!("every sequence of up to {}", many(depth, "command")),
                };
                let walks = match searched.walks {
                    0 => "no walks".to_string(),
                    walks => format!(
                        "{} of {} (seed {})",
                        many(walks, "walk"),
                        many(searched.walk_length, "command"),
                        searched.seed
                    ),
                };
                write!(f, "  {} run: {depth}, and {walks}", many(self.sequences, "sequence"))?;
                if searched.shrinks > 0 {
                    write!(f, "; {} more to shrink what the walks found", searched.shrinks)?;
                }
                Ok(())
            }
        }
    }
}

/// A rule broken, or part of the check not done: what is wrong, then the report.
#[derive(Clone, Debug)]
pub struct NotVerified {
    message: String,
    /// Boxed: a report is large, and most verifications pass.
    report: Box<Report>,
}

impl NotVerified {
    /// The report, when nothing is wrong; or what is, one line each, followed by the report.
    pub(super) fn unless(mut message: Vec<String>, report: Report) -> Result<Report, NotVerified> {
        if message.is_empty() {
            return Ok(report);
        }
        message.push(String::new());
        message.push(report.to_string());
        Err(NotVerified { message: message.join("\n"), report: Box::new(report) })
    }

    /// What is wrong: each rule broken, and each part of the check not done, then the report.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// What the verification did.
    #[must_use]
    pub fn report(&self) -> &Report {
        &self.report
    }

    /// What the verification did, taken.
    #[must_use]
    pub fn into_report(self) -> Report {
        *self.report
    }
}

impl fmt::Display for NotVerified {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for NotVerified {}

/// A rule broken, and the sequence that breaks it as a model's failure says it.
pub(super) fn broken(rule: &Rule) -> Vec<String> {
    let Some(breach) = &rule.breach else { return Vec::new() };
    let mut lines = vec![format!("{} is broken: {}", rule.title(), breach.detail())];
    lines.push("  The sequence that breaks it, as a story:".to_string());
    lines.extend(story_lines(breach.script().unwrap_or_default(), "    "));
    lines
}

/// `not proved: a relation is only checked (the relation prover is not ported)`, indented.
pub(super) fn only_checked(indent: &str, what: &str, prover: &str) -> Vec<String> {
    vec![format!("{indent}not proved: {what} only checked (the {prover} prover is not ported)")]
}

/// `1 command`, `2 commands`.
pub(super) fn many(count: usize, one: &str) -> String {
    if count == 1 { format!("1 {one}") } else { format!("{count} {one}s") }
}
