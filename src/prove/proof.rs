//! What a prover says of an aggregate: each command, each rule against
//! each command, and how a proof prints.

use super::{Counterexample, Death, Verdict};
use std::any::TypeId;
use std::fmt;
use std::time::Duration;

/// What the prover says of one command. See [`Prove`'s example](crate::prove::Prove#examples).
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct CommandProof {
    /// The command's name, as the aggregate lists it: `DepositMoney`.
    pub command: &'static str,
    /// How many paths through its handler the prover explored.
    pub paths: usize,
    /// Whether some state the invariants allow lets the command record an
    /// event. `None` when the prover could not tell.
    pub accepted: Option<bool>,
    /// Inputs on which the handler (or `evolve`) dies, confirmed concretely.
    pub dies: Option<Death>,
    /// What the handler did with a symbolic value that the prover does not follow, if any.
    pub not_translated: Option<String>,
    /// Why the prover stopped short of every path, if it did: too many paths, say.
    pub incomplete: Option<String>,
    /// How long the command's proof took.
    pub elapsed: Duration,
}

/// One rule against one command. See [`Prove`'s example](crate::prove::Prove#examples).
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Row {
    /// The command's name: `DepositMoney`.
    pub command: &'static str,
    /// How many paths the prover explored for the rule against the command.
    pub paths: usize,
    /// How the rule stands against the command.
    pub verdict: Verdict,
    /// How long the verdict took.
    pub elapsed: Duration,
}

/// One rule against every command. See [`Prove`'s example](crate::prove::Prove#examples).
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct RuleProof {
    /// The rule's own name: `NeverOverdrawn`.
    pub name: &'static str,
    /// An invariant, and whether the initial state keeps it; or a transition.
    pub kind: ProofKind,
    /// Its verdict against each command, in the order the aggregate lists them.
    pub commands: Vec<Row>,
}

impl RuleProof {
    /// Proved against every command, and holding initially.
    #[must_use]
    pub fn proved(&self) -> bool {
        self.kind != ProofKind::Invariant { initially: false }
            && self.commands.iter().all(|row| row.verdict.is_proved())
    }
}

/// The kind of rule a [`RuleProof`] proves. See [`Prove`'s example](crate::prove::Prove#examples).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ProofKind {
    /// An invariant.
    Invariant {
        /// Whether it holds on the initial state.
        initially: bool,
    },
    /// A transition, which holds of a step and not of a state.
    Transition,
}

impl fmt::Display for ProofKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ProofKind::Invariant { .. } => "invariant",
            ProofKind::Transition => "transition",
        })
    }
}

/// Whether the state stays one its type allows (`Symbolic::allowed`: each
/// field in its range): each proof starts from such a state, so the proofs
/// follow one another only when the initial state is one and every command
/// leaves one. Upstream's `schema` of each command.
/// See [`Prove`'s example](crate::prove::Prove#examples).
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Fits {
    /// Whether the initial state is one its type allows.
    pub initial: bool,
    /// Whether each command leaves a state its type allows, as its verdict.
    pub commands: Vec<Row>,
}

impl Fits {
    /// The initial state allowed, and every command proved to leave one.
    #[must_use]
    pub fn kept(&self) -> bool {
        self.initial && self.commands.iter().all(|row| row.verdict.is_proved())
    }
}

/// What a prover says of one aggregate. See [`Prove`'s example](crate::prove::Prove#examples).
#[derive(Clone, Debug)]
pub struct Proof {
    pub(crate) aggregate: &'static str,
    /// The aggregate's type: `Verify` takes the proof for the model's aggregate of this type.
    pub(crate) ty: TypeId,
    pub(crate) commands: Vec<CommandProof>,
    pub(crate) fits: Fits,
    pub(crate) rules: Vec<RuleProof>,
    pub(crate) assumptions: Vec<String>,
    pub(crate) elapsed: Duration,
}

impl Proof {
    /// The aggregate's name: `Account`.
    #[must_use]
    pub fn aggregate(&self) -> &'static str {
        self.aggregate
    }

    /// Every command the aggregate lists, in the order listed.
    #[must_use]
    pub fn commands(&self) -> &[CommandProof] {
        &self.commands
    }

    /// Whether the state stays one its type allows.
    #[must_use]
    pub fn fits(&self) -> &Fits {
        &self.fits
    }

    /// What it says of each invariant and transition, against every command.
    #[must_use]
    pub fn rules(&self) -> &[RuleProof] {
        &self.rules
    }

    /// What the proof takes for granted.
    #[must_use]
    pub fn assumptions(&self) -> &[String] {
        &self.assumptions
    }

    /// How long the whole proof took.
    #[must_use]
    pub fn elapsed(&self) -> Duration {
        self.elapsed
    }

    /// The verdict of a rule of the aggregate (by its own name:
    /// `NeverOverdrawn`) against a command, if the proof has both.
    #[must_use]
    pub fn verdict(&self, rule: &str, command: &str) -> Option<&Verdict> {
        self.rule(rule)?.commands.iter().find(|row| row.command == command).map(|row| &row.verdict)
    }

    /// What the proof says of a rule of the aggregate, by its own name, if it has it.
    #[must_use]
    pub fn rule(&self, rule: &str) -> Option<&RuleProof> {
        self.rules.iter().find(|r| r.name == rule)
    }

    /// What the proof says of a command, by its name, if it has it.
    #[must_use]
    pub fn command(&self, command: &str) -> Option<&CommandProof> {
        self.commands.iter().find(|c| c.command == command)
    }

    /// Every rule proved and holding initially, every command accepted
    /// somewhere and never dying, and the state kept one its type allows:
    /// upstream's `Prove.proved`.
    #[must_use]
    pub fn proved(&self) -> bool {
        self.commands.iter().all(|c| c.accepted != Some(false) && c.dies.is_none())
            && self.fits.kept()
            && self.rules.iter().all(RuleProof::proved)
    }
}

fn counterexample(f: &mut fmt::Formatter<'_>, c: &Counterexample, indent: &str) -> fmt::Result {
    writeln!(f, "{indent}state:   {}", c.state)?;
    writeln!(f, "{indent}command: {}", c.command)?;
    for context in &c.context {
        writeln!(f, "{indent}context: {context}")?;
    }
    writeln!(f, "{indent}now:     {}", c.now)?;
    writeln!(f, "{indent}sent as: {} at version {}", c.command_id, c.version)?;
    if !c.events.is_empty() {
        writeln!(f, "{indent}events:  {}", c.events)?;
        writeln!(f, "{indent}after:   {}", c.after)?;
    }
    Ok(())
}

impl fmt::Display for Proof {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "{} ({:.2?})", self.aggregate, self.elapsed)?;
        for c in &self.commands {
            let accepted = match c.accepted {
                Some(true) => "accepted",
                Some(false) => {
                    "NEVER accepted: no state the invariants allow lets it record an event"
                }
                None => "accepted: not decided",
            };
            let mark = if c.dies.is_some() || c.accepted == Some(false) {
                "✗"
            } else if c.accepted.is_none() || c.not_translated.is_some() {
                "?"
            } else {
                "✓"
            };
            writeln!(
                f,
                "  {mark} {}: {} paths, {accepted} ({:.2?})",
                c.command, c.paths, c.elapsed
            )?;
            if let Some(death) = &c.dies {
                writeln!(f, "    dies: {}", death.defect)?;
                counterexample(f, &death.counterexample, "      ")?;
            }
            if let Some(reason) = &c.not_translated {
                writeln!(f, "    not supported: {reason}")?;
            }
            if let Some(reason) = &c.incomplete {
                writeln!(f, "    incomplete: {reason}")?;
            }
        }
        writeln!(f, "  the state stays one its type allows")?;
        if !self.fits.initial {
            writeln!(f, "    ✗ the initial state is not one")?;
        }
        rows(f, &self.fits.commands)?;
        for rule in &self.rules {
            writeln!(f, "  {} {}", rule.kind, rule.name)?;
            if rule.kind == (ProofKind::Invariant { initially: false }) {
                writeln!(f, "    ✗ the initial state breaks it")?;
            }
            rows(f, &rule.commands)?;
        }
        Ok(())
    }
}

fn rows(f: &mut fmt::Formatter<'_>, rows: &[Row]) -> fmt::Result {
    for row in rows {
        let mark = if row.verdict.is_proved() { "✓" } else { "✗" };
        writeln!(
            f,
            "    {mark} {}: {} ({} paths, {:.2?})",
            row.command,
            row.verdict.label(),
            row.paths,
            row.elapsed
        )?;
        match &row.verdict {
            Verdict::Violated(c) => counterexample(f, c, "        ")?,
            Verdict::Proved => {}
            other => writeln!(f, "        {}", other.reason())?,
        }
    }
    Ok(())
}
