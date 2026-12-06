use std::fmt;

use super::RuleId;
use super::prover::{Proof, Unproved};
use super::search::Found;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleKind {
    /// What no state of an aggregate may be.
    Invariant,
    /// What no command may do to an aggregate's state.
    Transition,
    /// What no step of a decision may do to the instances it reads, together
    /// (upstream's decision `transitions`).
    DecisionTransition,
    /// True whenever nothing is left to react.
    ModelInvariant,
    /// True of every choice of a few instances, one for each aggregate it
    /// names, no two the same, whenever nothing is left to react (upstream's
    /// `Domain.Relation`).
    Relation,
    /// True once every reaction and scheduled command has run.
    Eventually,
    /// What some sequence of commands must reach.
    Sometimes,
}

impl fmt::Display for RuleKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            RuleKind::Invariant => "invariant",
            RuleKind::Transition | RuleKind::DecisionTransition => "transition",
            RuleKind::ModelInvariant => "model invariant",
            RuleKind::Relation => "relation",
            RuleKind::Eventually => "eventually",
            RuleKind::Sometimes => "sometimes",
        })
    }
}

/// How far a rule is known to hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// A prover proved it for every command, from every state the invariants
    /// allow, and no sequence run breaks it.
    Proved,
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
    pub id: RuleId,
    pub kind: RuleKind,
    pub standing: Standing,
    /// How many states, steps or sequences it was looked at in.
    pub seen: usize,
    /// For a rule a sequence breaks: the shortest sequence found that
    /// does, as the steps of a story.
    pub story: Option<Vec<String>>,
    /// For an aggregate's rule that is not proved: why. A proof starts from
    /// any state the rules allow, so it can fail on states no sequence reaches.
    pub unproved: Option<Unproved>,
}

/// What a verification did.
#[derive(Clone, Debug)]
pub struct Report {
    pub rules: Vec<Rule>,
    /// How many sequences were run, short ones and walks.
    pub sequences: usize,
    /// What every model keeps, broken by a sequence: the search stopped there.
    pub stopped: Option<Stopped>,
    /// What each prover given said, per aggregate.
    pub proofs: Vec<Proof>,
    /// With [`LockMode::Update`](super::LockMode::Update): each rule the lock
    /// no longer held the code to, locked again as it is.
    pub relocked: Vec<String>,
    /// The rules of a lock a prover cannot read, kept by name only: each with why.
    pub unread: Vec<String>,
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for rule in &self.rules {
            let (mark, standing) = match rule.standing {
                Standing::Proved => ("✓", "proved"),
                Standing::Checked => ("✓", "checked"),
                Standing::Reached => ("✓", "reached"),
                Standing::Broken => ("✗", "broken"),
                Standing::Unseen => ("?", "unseen"),
                Standing::Unreached => ("✗", "unreached"),
            };
            writeln!(
                f,
                "  {mark} {} ({}): {standing}, looked at {} times",
                rule.id, rule.kind, rule.seen
            )?;
            if let Some(unproved) = &rule.unproved {
                for line in unproved.lines("      ") {
                    writeln!(f, "{line}")?;
                }
            }
        }
        for proof in &self.proofs {
            for command in &proof.commands {
                if let Some(death) = &command.dies {
                    let c = &death.counterexample;
                    writeln!(
                        f,
                        "  ! {}.{} dies: {}, on {} from {}, a state the rules allow",
                        proof.aggregate, command.command, death.defect, c.command, c.state
                    )?;
                    if !c.steps.is_empty() {
                        writeln!(f, "      story.scenario()")?;
                        for step in &c.steps {
                            writeln!(f, "          {step}")?;
                        }
                    }
                }
            }
        }
        if !self.relocked.is_empty() {
            writeln!(f, "  Relocked with UPDATE_VERIFY_LOCK=1")?;
            for line in &self.relocked {
                writeln!(f, "    ! {line}")?;
            }
        }
        if !self.unread.is_empty() {
            writeln!(
                f,
                "Locked by name only, as the prover cannot read what they mean:"
            )?;
            for line in &self.unread {
                writeln!(f, "  {line}")?;
            }
        }
        write!(f, "  {} sequences run", self.sequences)
    }
}

/// What every model keeps, broken by a sequence: it settles, comes to
/// rest, defines every command it is sent, answers every call, its sagas
/// and its code never die. The search stops at the first.
#[derive(Clone, Debug)]
pub struct Stopped {
    /// What is kept: "the model settles".
    pub property: &'static str,
    /// What went wrong.
    pub detail: String,
    /// The sequence that breaks it, as the steps of a story.
    pub story: Vec<String>,
}

/// A rule (or a driver's property) is broken, or part of the check was not
/// done: what is wrong, then the report.
#[derive(Clone, Debug)]
pub struct NotVerified<R = Report> {
    pub message: String,
    /// Boxed: a report is large, and most verifications pass.
    pub report: Box<R>,
}

impl<R> fmt::Display for NotVerified<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl<R: fmt::Debug> std::error::Error for NotVerified<R> {}

impl<R: fmt::Display> NotVerified<R> {
    /// The report, when nothing is wrong; or what is, one line each,
    /// followed by the report.
    pub(super) fn unless(mut message: Vec<String>, report: R) -> Result<R, NotVerified<R>> {
        if message.is_empty() {
            return Ok(report);
        }
        message.push(String::new());
        message.push(report.to_string());
        Err(NotVerified {
            message: message.join("\n"),
            report: Box::new(report),
        })
    }
}

/// The report, or how the model is not verified: each rule a sequence
/// breaks, what every model keeps that one broke, the rules no sequence
/// looked at, and what of the check was left undone.
pub(super) struct Concluded<'a> {
    pub rules: Vec<Rule>,
    pub sequences: usize,
    pub broken: &'a HashMap<RuleId, Found>,
    pub stopped: Option<Stopped>,
    pub undone: Vec<String>,
    pub proofs: Vec<Proof>,
    pub relocked: Vec<String>,
    pub unread: Vec<String>,
}

pub(super) fn conclude(concluded: Concluded<'_>) -> Result<Report, NotVerified> {
    let Concluded {
        rules,
        sequences,
        broken,
        stopped,
        undone,
        proofs,
        relocked,
        unread,
    } = concluded;
    let mut message: Vec<String> = Vec::new();
    let mut found = |title: String, story: &[String]| {
        message.push(title);
        message.push("  The sequence that breaks it, as a story:".to_string());
        message.push("    story.scenario()".to_string());
        message.extend(story.iter().map(|line| format!("        {line}")));
    };
    for rule in &rules {
        if let Some(broken) = broken.get(&rule.id) {
            found(
                format!("{} ({}) is broken: {}", rule.id, rule.kind, broken.detail),
                &broken.story,
            );
        }
    }
    if let Some(stopped) = &stopped {
        found(
            format!("{} is broken: {}", stopped.property, stopped.detail),
            &stopped.story,
        );
    } else if undone.is_empty() {
        for rule in &rules {
            match rule.standing {
                Standing::Unreached => message.push(format!(
                    "{} (sometimes) is never reached: no sequence run gets there",
                    rule.id
                )),
                Standing::Unseen => message.push(format!(
                    "{} ({}) was never looked at: no command given reaches its {}",
                    rule.id,
                    rule.kind,
                    match rule.kind {
                        RuleKind::DecisionTransition => "decision, or none recorded an event",
                        _ => "aggregate",
                    }
                )),
                _ => {}
            }
        }
    }
    message.extend(undone);
    let report = Report {
        rules,
        sequences,
        stopped,
        proofs,
        relocked,
        unread,
    };
    NotVerified::unless(message, report)
}
