//! A story as data: the steps a verification prints for a counterexample, and every step a
//! story's `Display` writes as code.

use crate::Timestamp;
use crate::query::PageOptions;
use std::fmt;
use std::time::Duration;

/// What a `holds` step's probe asks the system's queries with. See [the verify module's
/// example](crate::verify#examples).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Probing {
    /// `.holds`: what the story carries.
    Carried,
    /// `.holds_as_provided`: what the run provided last, as a driver verification's invariant asks.
    AsProvided,
}

impl Probing {
    fn method(self) -> &'static str {
        match self {
            Probing::Carried => "holds",
            Probing::AsProvided => "holds_as_provided",
        }
    }
}

/// One step of a story, rendered by its `Display` as the story's code is
/// written: `.when(Deposit { amount: 5 })`. A verification prints its
/// counterexamples in these steps, and a story's `Display` writes each step
/// of its own that is code through them. The lines paste into a
/// `#[test] #[story]` fn, which runs them once a driver is added: values are
/// as they are written ([`Message::fmt_code`](crate::Message::fmt_code), which
/// a `#[story]` reads as written, and a time its quoted text),
/// and what only code can say (the state a history has to reach, a death, a
/// check) is a comment. See [the verify module's example](crate::verify#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ScriptStep {
    /// `.clock("2026-01-01T00:00:00.000Z")`
    Clock(Timestamp),
    /// `.provide(value)`
    Provide(String),
    /// `.when(command)`
    When(String),
    /// `.when_as("id", command)`: a command sent under an id the story names.
    WhenAs {
        /// The id it is sent under.
        id: String,
        /// The command, as it is written.
        command: String,
    },
    /// `.when(command)` and `.rejected(rejection)`: the command and the rejection it was refused with.
    Rejected {
        /// The command sent.
        command: String,
        /// The rejection it was refused with.
        rejection: String,
    },
    /// `.rejected(rejection)` apart from what was refused: after a `when_as` or a query.
    Rejection(String),
    /// `.replied(reply)`
    Replied(String),
    /// `.query(AccountTotal, input, answer)` and the other query steps, each named for what it
    /// expects and whether it reads a page.
    Query {
        /// The query's type.
        query: String,
        /// The query's input, as it is written.
        input: String,
        /// What it expects.
        expects: Expects,
    },
    /// `.clock("text")` with text that is no time.
    ClockText(String),
    /// `.advance(Duration::from_secs(90))`
    Advance(Duration),
    /// `.holds("name", /* the check */)` or `.holds_as_provided(..)`, as its
    /// probe asks: a check only code can say.
    Holds {
        /// The check's name.
        name: String,
        /// What its probe asks with.
        probing: Probing,
    },
    /// `.holds_rule("Account", "NeverOverdrawn")`: a rule of the model, by what owns it and its
    /// own name, held all along up to the step.
    HoldsRule {
        /// What owns it, as `Verify`'s report names it: the aggregate, the decision's command, or
        /// the model.
        owner: String,
        /// Its own name.
        rule: String,
    },
    /// The model's code died, while `command` was sent if one was: each
    /// line of the defect is a comment.
    Died {
        /// The command being sent when the code died, if one was.
        command: Option<String>,
        /// The defect it died of.
        defect: String,
    },
    /// A policy handling its event a second time, as delivery at least once may: a comment (a
    /// story delivers each event once).
    Redelivered(String),
    /// `.call::<Operation>(args)`
    Call {
        /// The operation's type, as the turbofish names it: `Score`.
        operation: String,
        /// The call's arguments.
        args: String,
    },
    /// `.succeed::<Operation>(output)`: a stubbed call answered with its output.
    Succeed {
        /// The operation's type, as the turbofish names it: `Score`.
        operation: String,
        /// The output it is answered with.
        output: String,
    },
    /// `.fail::<Operation>(error)`: a stubbed call answered with its declared error.
    Fail {
        /// The operation's type, as the turbofish names it: `Score`.
        operation: String,
        /// The error it is answered with.
        error: String,
    },
    /// `.given(&Aggregate::at("id"), [events])`
    Given {
        /// The aggregate's type: `Account`.
        aggregate: String,
        /// The id of the instance, which `at` takes: `a-1`.
        target: String,
        /// The events already committed on it, in order.
        events: Vec<String>,
    },
    /// `.then(&Aggregate::at("id"), [events])`, or `.then_nothing(&Aggregate::at("id"))` with none.
    Then {
        /// The aggregate's type: `Account`.
        aggregate: String,
        /// The id of the instance, which `at` takes: `a-1`.
        target: String,
        /// The events committed on it, in order.
        events: Vec<String>,
    },
}

impl ScriptStep {
    /// The command the step sends, as it is written, if it sends one.
    #[must_use]
    pub fn command(&self) -> Option<&str> {
        match self {
            ScriptStep::When(command)
            | ScriptStep::WhenAs { command, .. }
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
            ScriptStep::Provide(value) => write!(f, ".provide({value})"),
            ScriptStep::When(command) => write!(f, ".when({command})"),
            ScriptStep::WhenAs { id, command } => write!(f, ".when_as({id:?}, {command})"),
            ScriptStep::Rejected { command, rejection } => {
                write!(f, ".when({command})\n.rejected({rejection})")
            }
            ScriptStep::Rejection(rejection) => write!(f, ".rejected({rejection})"),
            ScriptStep::Replied(reply) => write!(f, ".replied({reply})"),
            ScriptStep::Query { query: name, input, expects } => query(f, name, input, expects),
            ScriptStep::ClockText(text) => write!(f, ".clock({text:?})"),
            ScriptStep::Advance(by) => write!(f, ".advance({})", duration(*by)),
            ScriptStep::Holds { name, probing } => {
                write!(f, ".{}({name:?}, /* the check */)", probing.method())
            }
            ScriptStep::HoldsRule { owner, rule } => write!(f, ".holds_rule({owner:?}, {rule:?})"),
            ScriptStep::Died { command, defect } => {
                let mut lines = defect.lines();
                if let Some(command) = command {
                    write!(f, ".when({command})  ")?;
                }
                write!(f, "// dies: {}", lines.next().unwrap_or_default())?;
                lines.try_for_each(|line| write!(f, "\n//   {line}"))
            }
            ScriptStep::Redelivered(policy) => write!(f, "// {policy}, handling its event again"),
            ScriptStep::Call { operation, args } => {
                write!(f, ".call::<{operation}>({args})")
            }
            ScriptStep::Succeed { operation, output } => {
                write!(f, ".succeed::<{operation}>({output})")
            }
            ScriptStep::Fail { operation, error } => write!(f, ".fail::<{operation}>({error})"),
            ScriptStep::Given { aggregate, target, events } => {
                write!(f, ".given(&{aggregate}::at({target:?}), [")?;
                for (i, event) in events.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    f.write_str(event)?;
                }
                f.write_str("])")
            }
            ScriptStep::Then { aggregate, target, events } if events.is_empty() => {
                write!(f, ".then_nothing(&{aggregate}::at({target:?}))")
            }
            ScriptStep::Then { aggregate, target, events } => {
                write!(f, ".then(&{aggregate}::at({target:?}), [")?;
                for (i, event) in events.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    f.write_str(event)?;
                }
                f.write_str("])")
            }
        }
    }
}

/// A value written in a [`ScriptStep`]: its Rust code, or a placeholder for a check only code can say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WrittenValue {
    /// The value, written as Rust code.
    Code(String),
    /// A check that only Rust code can say, rendered as a placeholder comment.
    Check,
}

impl WrittenValue {
    fn as_code(&self) -> &str {
        match self {
            WrittenValue::Code(code) => code,
            WrittenValue::Check => "/* a check */",
        }
    }
}

/// What a query step expects, together with the page options it reads.
/// See [`Story`'s example](crate::Story#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expects {
    /// An answer: `.query` or `.query_page`.
    Answer {
        /// The page it reads, if it reads one.
        page: Option<PageOptions>,
        /// The expected answer, or a check only code can say.
        expected: WrittenValue,
    },
    /// Rows of type `row`, one each: `.query_rows`.
    Rows {
        /// The page it reads.
        page: PageOptions,
        /// The row's type.
        row: String,
        /// The rows, in order.
        rows: Vec<WrittenValue>,
    },
    /// An answer a check holds: `.query_is` or `.query_page_is`.
    Holds {
        /// The page it reads, if it reads one.
        page: Option<PageOptions>,
    },
    /// A rejection, which the next step holds: `.query_rejected` or `.query_page_rejected`.
    Rejection {
        /// The page it reads, if it reads one.
        page: Option<PageOptions>,
    },
}

fn query(f: &mut fmt::Formatter<'_>, name: &str, input: &str, expects: &Expects) -> fmt::Result {
    let (method, page) = match expects {
        Expects::Answer { page, .. } => {
            (if page.is_some() { "query_page" } else { "query" }, page.as_ref())
        }
        Expects::Rows { page, .. } => ("query_rows", Some(page)),
        Expects::Holds { page } => {
            (if page.is_some() { "query_page_is" } else { "query_is" }, page.as_ref())
        }
        Expects::Rejection { page } => {
            (if page.is_some() { "query_page_rejected" } else { "query_rejected" }, page.as_ref())
        }
    };
    write!(f, ".{method}({name}, {input}")?;
    if let Some(page) = page {
        write!(f, ", PageOptions::new()")?;
        if let Some(after) = &page.after {
            write!(f, ".after({after:?})")?;
        }
        if let Some(take) = page.take {
            write!(f, ".take({take})")?;
        }
    }
    match expects {
        Expects::Answer { expected, .. } => {
            write!(f, ", {})", expected.as_code())
        }
        Expects::Rows { row, rows, .. } if rows.is_empty() => {
            write!(f, ", [] as [{row}; 0])")
        }
        Expects::Rows { rows, .. } => {
            f.write_str(", [")?;
            for (i, value) in rows.iter().enumerate() {
                if i > 0 {
                    f.write_str(", ")?;
                }
                f.write_str(value.as_code())?;
            }
            f.write_str("])")
        }
        Expects::Holds { .. } => f.write_str(", /* a check */)"),
        Expects::Rejection { .. } => f.write_str(")"),
    }
}

fn duration(by: Duration) -> impl fmt::Display {
    fmt::from_fn(move |f| {
        let millis = by.as_millis();
        if millis.is_multiple_of(1000) {
            write!(f, "Duration::from_secs({})", millis / 1000)
        } else {
            write!(f, "Duration::from_millis({millis})")
        }
    })
}

pub(crate) fn together(values: &[String]) -> String {
    match values {
        [one] => one.clone(),
        several => format!(
            "({})",
            fmt::from_fn(|f| {
                for (i, value) in several.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    f.write_str(value)?;
                }
                Ok(())
            })
        ),
    }
}

pub(crate) fn story_lines<'a>(
    steps: &'a [ScriptStep],
    indent: &'a str,
) -> impl Iterator<Item = String> + 'a {
    written_lines("Story::new()", steps.iter().map(ToString::to_string), indent)
}

/// A story's `Display` and the story `Verify` prints are both written by it.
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
mod tests;
