//! What a prover said of a rule it does not prove, as a report says it.

use crate::prove::Verdict;
use crate::story::story_lines;
use crate::verify::Unproved;

/// The lines a report shows of what a prover said of a rule it does not prove, indented:
/// none when no prover was given.
pub(in crate::verify) fn said(unproved: &Unproved, indent: &str) -> Vec<String> {
    match unproved {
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
        Unproved::ReadByDecision { aggregate, decision } => vec![format!(
            "{indent}not proved: the decision {decision} reads {aggregate} and may record on it, and a decision is not proved"
        )],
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
        Unproved::NoProof
        | Unproved::Decision
        | Unproved::Relation
        | Unproved::Initially
        | Unproved::StartsOutside => Vec::new(),
    }
}
