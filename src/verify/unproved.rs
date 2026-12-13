//! Why a rule no sequence breaks is not proved, as a report says it.

use crate::prove::{Gap, Verdict};
use crate::story::story_lines;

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
