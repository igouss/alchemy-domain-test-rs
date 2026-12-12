//! A story as data: the steps a verification prints for a counterexample.

use crate::time::Timestamp;
use std::fmt;

/// One step of a story a verification prints, rendered by its `Display`
/// as the story's code is written: `.when(Deposit { amount: 5 })`. The lines
/// paste into a `#[test] #[story]` fn, which runs them once a driver is
/// added: values are their `Debug` forms, which a `#[story]` reads as
/// written (a time is its quoted text), and what only code can say (the
/// state a history has to reach, a death) is a comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptStep {
    /// `.clock("2026-01-01T00:00:00.000Z")`
    Clock(Timestamp),
    /// The state the story goes on from, which a history has to reach: a comment.
    FromState(String),
    /// `.provide(value)`
    Provide(String),
    /// `.when(command)`
    When(String),
    /// `.when(command)` and `.rejected(rejection)`: the command and the rejection it was refused with.
    Rejected {
        /// The command sent, as `Debug` shows it.
        command: String,
        /// The rejection it was refused with, as `Debug` shows it.
        rejection: String,
    },
    /// The model's code died, while `command` was sent if one was: each
    /// line of the defect is a comment.
    Died {
        /// The command being sent when the code died, if one was, as `Debug` shows it.
        command: Option<String>,
        /// The defect it died of: each of its lines is a comment.
        defect: String,
    },
    /// `.call_with::<Operation>(args)`
    Call {
        /// The operation's type, as the turbofish names it: `Score`.
        operation: String,
        /// The call's arguments, as `Debug` shows them.
        args: String,
    },
    /// `.succeed::<Operation>(value)` for `Ok`, `.fail::<Operation>(error)` for `Err`.
    Answer {
        /// The operation's type, as the turbofish names it: `Score`.
        operation: String,
        /// Its output (`Ok`) or its declared error (`Err`), as `Debug` shows it.
        answer: Result<String, String>,
    },
    /// `.then(&Aggregate::at("id"), [events])`, or `.then_nothing(&Aggregate::at("id"))` with none.
    Then {
        /// The aggregate's type: `Account`.
        aggregate: String,
        /// The id of the instance, which `at` takes: `a-1`.
        target: String,
        /// The events committed on it, in order, each as `Debug` shows it.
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
            | ScriptStep::Died { command: Some(command), .. } => Some(command),
            _ => None,
        }
    }
}

impl fmt::Display for ScriptStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScriptStep::Clock(at) => write!(f, ".clock({at:?})"),
            ScriptStep::FromState(state) => write!(f, "// from {state}, a state the rules allow"),
            ScriptStep::Provide(value) => write!(f, ".provide({value})"),
            ScriptStep::When(command) => write!(f, ".when({command})"),
            ScriptStep::Rejected { command, rejection } => {
                write!(f, ".when({command})\n.rejected({rejection})")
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
                write!(f, ".call_with::<{operation}>({args})")
            }
            ScriptStep::Answer { operation, answer: Ok(value) } => {
                write!(f, ".succeed::<{operation}>({value})")
            }
            ScriptStep::Answer { operation, answer: Err(error) } => {
                write!(f, ".fail::<{operation}>({error})")
            }
            ScriptStep::Then { aggregate, target, events } if events.is_empty() => {
                write!(f, ".then_nothing(&{aggregate}::at({target:?}))")
            }
            ScriptStep::Then { aggregate, target, events } => {
                write!(f, ".then(&{aggregate}::at({target:?}), [{}])", events.join(", "))
            }
        }
    }
}

/// The story that takes `steps`, one line each: `Story::new()` at
/// `indent`, and each step's lines four spaces further in.
pub(crate) fn story_lines<'a>(
    steps: &'a [ScriptStep],
    indent: &'a str,
) -> impl Iterator<Item = String> + 'a {
    written_lines("Story::new()", steps.iter().map(ToString::to_string), indent)
}

/// A story's lines: `head` at `indent`, and the lines of each step, as written, four spaces
/// further in. A story's `Display` and the story `Verify` prints are both written by it.
pub(crate) fn written_lines<'a>(
    head: &str,
    steps: impl Iterator<Item = String> + 'a,
    indent: &'a str,
) -> impl Iterator<Item = String> + 'a {
    let lines = steps.flat_map(move |shown| {
        shown.lines().map(|line| format!("{indent}    {line}")).collect::<Vec<_>>()
    });
    std::iter::once(format!("{indent}{head}")).chain(lines)
}

#[cfg(test)]
mod tests {
    use super::{ScriptStep, story_lines};
    use crate::time::Timestamp;

    #[test]
    fn each_step_prints_as_the_code_of_a_story() {
        let at = Timestamp::parse("2026-01-01T00:00:00.000Z").expect("a time");
        let steps = [
            ScriptStep::Clock(at),
            ScriptStep::FromState("Counter { value: 1 }".into()),
            ScriptStep::Provide("CurrentActor(\"sam\")".into()),
            ScriptStep::When("Add(1)".into()),
            ScriptStep::Rejected { command: "Add(2)".into(), rejection: "TooMany".into() },
            ScriptStep::Call { operation: "Score".into(), args: "Score { total: 5 }".into() },
            ScriptStep::Answer {
                operation: "Score".into(),
                answer: Ok("Scored { risk: 9 }".into()),
            },
            ScriptStep::Answer { operation: "Score".into(), answer: Err("Unavailable".into()) },
            ScriptStep::Then {
                aggregate: "Counter".into(),
                target: "c-1".into(),
                events: vec!["Added(1)".into(), "Added(2)".into()],
            },
            ScriptStep::Then { aggregate: "Counter".into(), target: "c-2".into(), events: vec![] },
            ScriptStep::Died {
                command: Some("Add(3)".into()),
                defect: "overflow\nin two lines".into(),
            },
            ScriptStep::Died { command: None, defect: "a rule panics".into() },
        ];
        assert_eq!(
            story_lines(&steps, "  ").collect::<Vec<_>>(),
            [
                "  Story::new()",
                "      .clock(\"2026-01-01T00:00:00.000Z\")",
                "      // from Counter { value: 1 }, a state the rules allow",
                "      .provide(CurrentActor(\"sam\"))",
                "      .when(Add(1))",
                "      .when(Add(2))",
                "      .rejected(TooMany)",
                "      .call_with::<Score>(Score { total: 5 })",
                "      .succeed::<Score>(Scored { risk: 9 })",
                "      .fail::<Score>(Unavailable)",
                "      .then(&Counter::at(\"c-1\"), [Added(1), Added(2)])",
                "      .then_nothing(&Counter::at(\"c-2\"))",
                "      .when(Add(3))  // dies: overflow",
                "      //   in two lines",
                "      // dies: a rule panics",
            ]
        );
        let commands: Vec<_> = steps.iter().filter_map(ScriptStep::command).collect();
        assert_eq!(commands, ["Add(1)", "Add(2)", "Add(3)"]);
    }
}
