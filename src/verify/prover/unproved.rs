//! Why a rule no sequence breaks is not proved, as a report says it.

use super::Verdict;
use crate::story::story_lines;
use std::fmt;

/// Why a rule no sequence breaks is not proved.
#[derive(Clone, Debug)]
pub enum Unproved {
    /// No prover was given for its aggregate.
    NoProof,
    /// A decision's own rule: upstream's `Prove.decision`, which proves
    /// them, is not ported.
    Decision,
    /// A relation of the model: upstream's relation proof is not ported.
    Relation,
    /// The proof fails on this command.
    Verdict {
        /// The command the proof fails on.
        command: &'static str,
        /// How the rule stands against it.
        verdict: Verdict,
    },
    /// Every command keeps it, and the initial state breaks it.
    Initially,
    /// Every command keeps it from a state its type allows, and this
    /// command may leave one it does not: no proof starts from there.
    Leaves {
        /// The command that may leave a state its type does not allow.
        command: &'static str,
        /// Its verdict on leaving one its type allows.
        verdict: Verdict,
    },
    /// Every command keeps it from a state its type allows, and the
    /// initial state is not one.
    StartsOutside,
    /// The proof holds, and does not cover the model as `Verify` runs it.
    NotCovered(Gap),
}

/// Where a proof of an aggregate falls short of the model as `Verify` runs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gap {
    /// A command the model's aggregate lists that the proof does not
    /// decide, or does not hold a rule against, whether or not anything
    /// sends it: the prover left it out.
    Command {
        /// The aggregate that lists it: `Account`.
        aggregate: &'static str,
        /// The command the proof leaves out.
        command: String,
    },
    /// A decision of the model reads the aggregate, and may record on it: a
    /// decision is not proved.
    Decision {
        /// The aggregate the decision reads: `Account`.
        aggregate: &'static str,
        /// The decision, which no proof covers.
        decision: String,
    },
}

impl fmt::Display for Gap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Gap::Command { aggregate, command } => write!(
                f,
                "{command} is a command of {aggregate} that the proof does not cover: its prover left it out"
            ),
            Gap::Decision { aggregate, decision } => write!(
                f,
                "the decision {decision} reads {aggregate} and may record on it, and a decision is not proved"
            ),
        }
    }
}

impl Unproved {
    /// The lines a report shows, indented.
    pub(in crate::verify) fn lines(&self, indent: &str) -> Vec<String> {
        match self {
            Unproved::NoProof => Vec::new(),
            Unproved::Decision => vec![format!(
                "{indent}not proved: a decision's rules are only checked (the decision prover is not ported)"
            )],
            Unproved::Relation => vec![format!(
                "{indent}not proved: a relation is only checked (the relation prover is not ported)"
            )],
            Unproved::Initially => vec![format!("{indent}not proved: the initial state breaks it")],
            Unproved::StartsOutside => vec![format!(
                "{indent}not proved: proved only from a state its type allows, and the initial state is not one"
            )],
            Unproved::Leaves { command, verdict } => match verdict {
                Verdict::Violated(c) => vec![format!(
                    "{indent}not proved: proved only from a state its type allows, which {command} leaves: {} takes {} to {}",
                    c.command, c.state, c.after
                )],
                other => vec![format!(
                    "{indent}not proved: proved only from a state its type allows, and whether {command} leaves one is {}: {}",
                    other.label(),
                    other.reason()
                )],
            },
            Unproved::NotCovered(gap) => vec![format!("{indent}not proved: {gap}")],
            Unproved::Verdict { command, verdict } => match verdict {
                Verdict::Violated(c) => {
                    let mut lines = vec![
                        format!(
                            "{indent}not proved: {} breaks it from {}, a state the rules allow",
                            c.command, c.state
                        ),
                        format!(
                            "{indent}No sequence that was run reaches that state. If none can, say so in an invariant, and this one is proved."
                        ),
                    ];
                    if !c.steps.is_empty() {
                        lines.push(format!("{indent}From that state, as a story:"));
                        lines.extend(story_lines(&c.steps, &format!("{indent}  ")));
                    }
                    lines
                }
                other => vec![format!(
                    "{indent}not proved for {command}: {}: {}",
                    other.label(),
                    other.reason()
                )],
            },
        }
    }
}
