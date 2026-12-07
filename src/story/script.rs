//! A story as data: the steps a verification prints for a counterexample,
//! for a user to paste into a test and run. Values are their `Debug` forms,
//! which a story may need written as Rust (`.into()` on a string, say).

use crate::time::Timestamp;
use std::fmt;

/// One step of a story a verification prints, rendered by its `Display`
/// as the story's code is written: `.when(Deposit { amount: 5 })`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptStep {
    /// `.clock(Timestamp::parse("2026-01-01T00:00:00.000Z").unwrap())`
    Clock(Timestamp),
    /// The state the story goes on from, which a history has to reach: a comment.
    FromState(String),
    /// `.provide(value)`
    Provide(String),
    /// `.when(command)`
    When(String),
    /// `.when(command)`, with the rejection it was refused with as a comment.
    Rejected { command: String, rejection: String },
    /// The model's code died, while `command` was sent if one was: each
    /// line of the defect is a comment.
    Died {
        command: Option<String>,
        defect: String,
    },
    /// `.call::<Operation>(|op| *op == args)`
    Call { operation: String, args: String },
    /// `.succeed::<Operation>(value)` for `Ok`, `.fail::<Operation>(error)` for `Err`.
    Answer {
        operation: String,
        answer: Result<String, String>,
    },
    /// `.then(&Aggregate::at("id"), [events])`
    Then {
        aggregate: &'static str,
        target: String,
        events: Vec<String>,
    },
}

impl ScriptStep {
    /// The command the step sends, as `Debug` shows it, if it sends one.
    #[must_use]
    pub fn command(&self) -> Option<&str> {
        match self {
            ScriptStep::When(command)
            | ScriptStep::Rejected { command, .. }
            | ScriptStep::Died {
                command: Some(command),
                ..
            } => Some(command),
            _ => None,
        }
    }
}

impl fmt::Display for ScriptStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScriptStep::Clock(at) => {
                write!(f, ".clock(Timestamp::parse({:?}).unwrap())", at.to_iso())
            }
            ScriptStep::FromState(state) => write!(f, "// from {state}, a state the rules allow"),
            ScriptStep::Provide(value) => write!(f, ".provide({value})"),
            ScriptStep::When(command) => write!(f, ".when({command})"),
            ScriptStep::Rejected { command, rejection } => {
                write!(f, ".when({command})  // rejected: {rejection}")
            }
            ScriptStep::Died { command, defect } => {
                let mut lines = defect.lines();
                if let Some(command) = command {
                    write!(f, ".when({command})  ")?;
                }
                write!(f, "// dies: {}", lines.next().unwrap_or_default())?;
                lines.try_for_each(|line| write!(f, "\n//   {line}"))
            }
            ScriptStep::Call { operation, args } => {
                write!(f, ".call::<{operation}>(|op| *op == {args})")
            }
            ScriptStep::Answer {
                operation,
                answer: Ok(value),
            } => write!(f, ".succeed::<{operation}>({value})"),
            ScriptStep::Answer {
                operation,
                answer: Err(error),
            } => write!(f, ".fail::<{operation}>({error})"),
            ScriptStep::Then {
                aggregate,
                target,
                events,
            } => write!(
                f,
                ".then(&{aggregate}::at({target:?}), [{}])",
                events.join(", ")
            ),
        }
    }
}

/// The story that takes `steps`, one line each: `story.scenario()` at
/// `indent`, and each step's lines four spaces further in.
pub(crate) fn scenario_lines<'a>(
    steps: &'a [ScriptStep],
    indent: &'a str,
) -> impl Iterator<Item = String> + 'a {
    let lines = steps.iter().flat_map(move |step| {
        let shown = step.to_string();
        shown
            .lines()
            .map(|line| format!("{indent}    {line}"))
            .collect::<Vec<_>>()
    });
    std::iter::once(format!("{indent}story.scenario()")).chain(lines)
}

#[cfg(test)]
mod tests {
    use super::{ScriptStep, scenario_lines};
    use crate::time::Timestamp;

    #[test]
    fn each_step_prints_as_the_code_of_a_story() {
        let at = Timestamp::parse("2026-01-01T00:00:00.000Z").expect("a time");
        let steps = [
            ScriptStep::Clock(at),
            ScriptStep::FromState("Counter { value: 1 }".into()),
            ScriptStep::Provide("CurrentActor(\"sam\")".into()),
            ScriptStep::When("Add(1)".into()),
            ScriptStep::Rejected {
                command: "Add(2)".into(),
                rejection: "TooMany".into(),
            },
            ScriptStep::Call {
                operation: "Score".into(),
                args: "Score { total: 5 }".into(),
            },
            ScriptStep::Answer {
                operation: "Score".into(),
                answer: Ok("Scored { risk: 9 }".into()),
            },
            ScriptStep::Answer {
                operation: "Score".into(),
                answer: Err("Unavailable".into()),
            },
            ScriptStep::Then {
                aggregate: "Counter",
                target: "c-1".into(),
                events: vec!["Added(1)".into(), "Added(2)".into()],
            },
            ScriptStep::Died {
                command: Some("Add(3)".into()),
                defect: "overflow\nin two lines".into(),
            },
            ScriptStep::Died {
                command: None,
                defect: "a rule panics".into(),
            },
        ];
        assert_eq!(
            scenario_lines(&steps, "  ").collect::<Vec<_>>(),
            [
                "  story.scenario()",
                "      .clock(Timestamp::parse(\"2026-01-01T00:00:00.000Z\").unwrap())",
                "      // from Counter { value: 1 }, a state the rules allow",
                "      .provide(CurrentActor(\"sam\"))",
                "      .when(Add(1))",
                "      .when(Add(2))  // rejected: TooMany",
                "      .call::<Score>(|op| *op == Score { total: 5 })",
                "      .succeed::<Score>(Scored { risk: 9 })",
                "      .fail::<Score>(Unavailable)",
                "      .then(&Counter::at(\"c-1\"), [Added(1), Added(2)])",
                "      .when(Add(3))  // dies: overflow",
                "      //   in two lines",
                "      // dies: a rule panics",
            ]
        );
        let commands: Vec<_> = steps.iter().filter_map(ScriptStep::command).collect();
        assert_eq!(commands, ["Add(1)", "Add(2)", "Add(3)"]);
    }
}
