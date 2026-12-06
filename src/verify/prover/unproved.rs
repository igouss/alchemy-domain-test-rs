//! Why a rule no sequence breaks is not proved, as a report says it.

use super::Verdict;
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
        command: &'static str,
        verdict: Verdict,
    },
    /// Every command keeps it, and the initial state breaks it.
    Initially,
    /// Every command keeps it from a state its type allows, and this
    /// command may leave one it does not: no proof starts from there.
    Leaves {
        command: &'static str,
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
        aggregate: &'static str,
        command: String,
    },
    /// A decision of the model reads the aggregate, and may record on it: a
    /// decision is not proved.
    Decision {
        aggregate: &'static str,
        decision: String,
    },
    /// `Verify` provides a service the proof takes as absent.
    Service { service: &'static str },
}

impl fmt::Display for Gap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Gap::Command { aggregate, command } => write!(
                f,
                "{command} is a command of {aggregate} that the proof does not cover: its prover left it out"
            ),
            Gap::Decision {
                aggregate,
                decision,
            } => write!(
                f,
                "the decision {decision} reads {aggregate} and may record on it, and a decision is not proved"
            ),
            Gap::Service { service } => write!(
                f,
                "Verify provides {service}, which the proof takes as absent: add .context::<{service}>()"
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
                        lines.push(format!("{indent}  story.scenario()"));
                        lines.extend(c.steps.iter().map(|step| format!("{indent}      {step}")));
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
