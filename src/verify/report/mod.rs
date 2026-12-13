//! What a verification did: each rule it held the model or the system to, how far each holds,
//! and the shortest sequence found that breaks it.

mod rule;
mod unproved;

pub use rule::{Answered, Breach, Rule, RuleKind, Sequence, Standing};
pub use unproved::Unproved;

use super::RuleId;
use super::builder::Faults;
use super::proving::{Proofs, deaths};
use crate::story::story_lines;
use std::fmt;

/// What a verification did, of a model ([`Verify::new`](crate::Verify::new)) or of a system
/// behind a driver ([`Verify::driver`](crate::Verify::driver)).
/// See [the module's example](crate::verify#examples).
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
    /// A model's: what each prover said, how the lock held, and the faults its sequences ran with.
    Model { proofs: Proofs, relocked: Vec<String>, unread: Vec<String>, faults: Faults },
    /// A driver's: how far the search went.
    Driver(Searched),
}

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

    /// Each breach found: each rule's in [`rules`](Self::rules)' order, then the one that
    /// [`stopped`](Self::stopped) the search. See [the crate's example](crate#examples).
    pub fn breaches(&self) -> impl Iterator<Item = &Breach> {
        self.rules.iter().chain(&self.stopped).filter_map(Rule::breach)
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
            Ran::Model { proofs, relocked, unread, faults } => {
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
                write!(f, "  {} sequences run", self.sequences)?;
                if faults.reorder && self.sequences > 0 {
                    write!(f, ", with each reaction also run behind the others that wait")?;
                }
                Ok(())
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
/// See [the module's example](crate::verify#examples).
#[derive(Clone, Debug)]
pub struct NotVerified {
    message: String,
    /// Boxed: a report is large, and most verifications pass.
    report: Box<Report>,
}

impl NotVerified {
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

pub(super) fn broken(rule: &Rule) -> Vec<String> {
    let Some(breach) = &rule.breach else { return Vec::new() };
    let mut lines = vec![format!("{} is broken: {}", rule.title(), breach.detail())];
    lines.push(if breach.ran_out_of_order() {
        "  The sequence that breaks it, run with a reaction behind one ready before it (a story \
         runs them in the order written, so pasted it does not replay this order), as a story:"
            .to_string()
    } else {
        "  The sequence that breaks it, as a story:".to_string()
    });
    lines.extend(story_lines(breach.sequence().steps(), "    "));
    lines
}

pub(super) fn many(count: usize, one: &str) -> String {
    if count == 1 { format!("1 {one}") } else { format!("{count} {one}s") }
}
