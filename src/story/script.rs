//! A story as data: the steps a verification prints for a counterexample, and every step a
//! story's `Display` writes as code.

use crate::dynamic::Advance;
use crate::query::PageOptions;
use crate::time::Timestamp;
use std::fmt;
use std::time::Duration;

/// One step of a story, rendered by its `Display` as the story's code is
/// written: `.when(Deposit { amount: 5 })`. A verification prints its
/// counterexamples in these steps, and a story's `Display` writes each step
/// of its own that is code through them. The lines paste into a
/// `#[test] #[story]` fn, which runs them once a driver is added: values are
/// as they are written (their `Debug` forms, which a `#[story]` reads as
/// written, a time its quoted text; a dynamic story's each a `Val::new(..)`),
/// and what only code can say (the state a history has to reach, a death, a
/// check) is a comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptStep {
    /// `.clock("2026-01-01T00:00:00.000Z")`
    Clock(Timestamp),
    /// The state the story goes on from, which a history has to reach: a comment.
    FromState(String),
    /// `.provide(value)`
    Provide(String),
    /// `.provide("name", value)`: a service provided under a name.
    ProvideNamed {
        /// The name it is provided under.
        name: String,
        /// The service, as it is written.
        value: String,
    },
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
        /// The command sent, as `Debug` shows it.
        command: String,
        /// The rejection it was refused with, as `Debug` shows it.
        rejection: String,
    },
    /// `.rejected(rejection)` apart from what was refused: after a `when_as` or a query.
    Rejection(String),
    /// `.replied(reply)`
    Replied(String),
    /// `.query(AccountTotal, input, answer)` and the other query steps, each named for what it
    /// expects and whether it reads a page.
    Query {
        /// The query: its type, or its name in a dynamic story (`.query("Total", ..)`).
        query: String,
        /// Whether the story is dynamic: its query is named, it always reads a page, and what it
        /// expects is a `Check` of each value.
        dynamic: bool,
        /// The query's input, as it is written.
        input: String,
        /// The page it reads, if it reads one.
        page: Option<PageOptions>,
        /// What it expects.
        expects: Expects,
    },
    /// `.clock("text")` with text that is no time.
    ClockText(String),
    /// `.advance(Duration::from_secs(90))`, or the advance a dynamic story writes otherwise.
    Advance(Advance),
    /// `.holds("name", /* the check */)`: a check only code can say.
    Holds(String),
    /// The model's code died, while `command` was sent if one was: each
    /// line of the defect is a comment.
    Died {
        /// The command being sent when the code died, if one was, as `Debug` shows it.
        command: Option<String>,
        /// The defect it died of: each of its lines is a comment.
        defect: String,
    },
    /// `.call::<Operation>(args)`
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
    /// The `.provide(..)` of the request contexts a command is sent with,
    /// each as `Debug` shows it: one alone, or several as their tuple, which a
    /// story provides as one value; none for none.
    #[must_use]
    pub fn provide_all(contexts: &[String]) -> Option<ScriptStep> {
        (!contexts.is_empty()).then(|| ScriptStep::Provide(together(contexts)))
    }

    /// The command the step sends, as `Debug` shows it, if it sends one.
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
            ScriptStep::FromState(state) => write!(f, "// from {state}, a state the rules allow"),
            ScriptStep::Provide(value) => write!(f, ".provide({value})"),
            ScriptStep::ProvideNamed { name, value } => write!(f, ".provide({name:?}, {value})"),
            ScriptStep::When(command) => write!(f, ".when({command})"),
            ScriptStep::WhenAs { id, command } => write!(f, ".when_as({id:?}, {command})"),
            ScriptStep::Rejected { command, rejection } => {
                write!(f, ".when({command})\n.rejected({rejection})")
            }
            ScriptStep::Rejection(rejection) => write!(f, ".rejected({rejection})"),
            ScriptStep::Replied(reply) => write!(f, ".replied({reply})"),
            ScriptStep::Query { query: name, dynamic, input, page, expects } => {
                query(f, name, *dynamic, input, page.as_ref(), expects)
            }
            ScriptStep::ClockText(text) => write!(f, ".clock({text:?})"),
            ScriptStep::Advance(Advance::By(by)) => write!(f, ".advance({})", duration(*by)),
            ScriptStep::Advance(Advance::Back(by)) => {
                write!(f, ".advance(Advance::Back({}))", duration(*by))
            }
            ScriptStep::Advance(Advance::Invalid(text)) => {
                write!(f, ".advance(Advance::Invalid({text:?}))")
            }
            ScriptStep::Holds(name) => write!(f, ".holds({name:?}, /* the check */)"),
            ScriptStep::Died { command, defect } => {
                let mut lines = defect.lines();
                if let Some(command) = command {
                    write!(f, ".when({command})  ")?;
                }
                write!(f, "// dies: {}", lines.next().unwrap_or_default())?;
                lines.try_for_each(|line| write!(f, "\n//   {line}"))
            }
            ScriptStep::Call { operation, args } => {
                write!(f, ".call::<{operation}>({args})")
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

/// What a query step expects: each value as it is written, or `None` for a check only code
/// can say (a comment).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expects {
    /// An answer: `.query`.
    Answer(Option<String>),
    /// Rows of type `row`, one each: `.query_rows`.
    Rows {
        /// The row's type.
        row: String,
        /// The rows, in order.
        rows: Vec<Option<String>>,
    },
    /// An answer a check holds: `.query_is`.
    Holds,
    /// A rejection, which the next step holds: `.query_rejected`.
    Rejection,
}

/// A query step, as it is written: `.method(Query, input, page, expected)`, the query named
/// by its type, or quoted in a dynamic story.
fn query(
    f: &mut fmt::Formatter<'_>,
    name: &str,
    dynamic: bool,
    input: &str,
    page: Option<&PageOptions>,
    expects: &Expects,
) -> fmt::Result {
    let page = page.cloned().or_else(|| dynamic.then(PageOptions::new));
    let paged = page.is_some() && !dynamic;
    let expected = |value: &Option<String>| match value {
        None => "/* a check */".to_string(),
        Some(value) if dynamic => format!("Check::equals({value})"),
        Some(value) => value.clone(),
    };
    let (method, last) = match expects {
        Expects::Answer(value) => {
            (if paged { "query_page" } else { "query" }.to_string(), Some(expected(value)))
        }
        Expects::Rows { row, rows } => {
            let rows: Vec<String> = rows.iter().map(expected).collect();
            let rows = if rows.is_empty() && !dynamic {
                format!("[] as [{row}; 0]")
            } else {
                format!("[{}]", rows.join(", "))
            };
            let method =
                if dynamic { format!("query_rows::<{row}>") } else { "query_rows".to_string() };
            (method, Some(rows))
        }
        Expects::Holds => {
            (if paged { "query_page_is" } else { "query_is" }.to_string(), Some(expected(&None)))
        }
        Expects::Rejection => {
            (if paged { "query_page_rejected" } else { "query_rejected" }.to_string(), None)
        }
    };
    if dynamic {
        write!(f, ".{method}({name:?}, {input}")?;
    } else {
        write!(f, ".{method}({name}, {input}")?;
    }
    if let Some(page) = page {
        write!(f, ", PageOptions::new()")?;
        if let Some(after) = &page.after {
            write!(f, ".after({after:?})")?;
        }
        if let Some(take) = page.take {
            write!(f, ".take({take})")?;
        }
    }
    match last {
        Some(last) => write!(f, ", {last})"),
        None => write!(f, ")"),
    }
}

/// A duration, in whole seconds when it is some.
fn duration(by: Duration) -> String {
    let millis = by.as_millis();
    if millis % 1000 == 0 {
        format!("Duration::from_secs({})", millis / 1000)
    } else {
        format!("Duration::from_millis({millis})")
    }
}

/// Values written as one: one alone, or several as their tuple, as `Debug` writes it.
pub(crate) fn together(values: &[String]) -> String {
    match values {
        [one] => one.clone(),
        several => format!("({})", several.join(", ")),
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
    use super::{Expects, ScriptStep, story_lines};
    use crate::dynamic::Advance;
    use crate::query::PageOptions;
    use crate::time::Timestamp;
    use std::time::Duration;

    #[test]
    fn each_step_prints_as_the_code_of_a_story() {
        let at = Timestamp::parse("2026-01-01T00:00:00.000Z").expect("a time");
        let steps = [
            ScriptStep::Clock(at),
            ScriptStep::FromState("Counter { value: 1 }".into()),
            ScriptStep::provide_all(&["Operator(\"sam\")".into(), "Desk(\"front\")".into()])
                .expect("two contexts"),
            ScriptStep::ProvideNamed { name: "actor".into(), value: "\"sam\"".into() },
            ScriptStep::When("Add(1)".into()),
            ScriptStep::Rejected { command: "Add(2)".into(), rejection: "TooMany".into() },
            ScriptStep::WhenAs { id: "add-4".into(), command: "Val::new(Add(4))".into() },
            ScriptStep::Rejection("Val::new(TooMany)".into()),
            ScriptStep::Replied("Count(1)".into()),
            ScriptStep::Query {
                query: "Counts".into(),
                dynamic: false,
                input: "All".into(),
                page: None,
                expects: Expects::Rows { row: "Row".into(), rows: vec![] },
            },
            ScriptStep::ClockText("soon".into()),
            ScriptStep::Advance(Advance::By(Duration::from_secs(90))),
            ScriptStep::Advance(Advance::Back(Duration::from_millis(1500))),
            ScriptStep::Advance(Advance::Invalid("a while".into())),
            ScriptStep::Holds("Positive".into()),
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
                "      .provide((Operator(\"sam\"), Desk(\"front\")))",
                "      .provide(\"actor\", \"sam\")",
                "      .when(Add(1))",
                "      .when(Add(2))",
                "      .rejected(TooMany)",
                "      .when_as(\"add-4\", Val::new(Add(4)))",
                "      .rejected(Val::new(TooMany))",
                "      .replied(Count(1))",
                "      .query_rows(Counts, All, [] as [Row; 0])",
                "      .clock(\"soon\")",
                "      .advance(Duration::from_secs(90))",
                "      .advance(Advance::Back(Duration::from_millis(1500)))",
                "      .advance(Advance::Invalid(\"a while\"))",
                "      .holds(\"Positive\", /* the check */)",
                "      .call::<Score>(Score { total: 5 })",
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
        assert_eq!(commands, ["Add(1)", "Add(2)", "Val::new(Add(4))", "Add(3)"]);
    }

    /// A query step is named for what it expects and whether it reads a page; a dynamic story's
    /// names its query and always reads a page.
    #[test]
    fn a_query_step_prints_as_the_query_it_asks() {
        let query = |dynamic, input: &str, page, expects| ScriptStep::Query {
            query: "Total".into(),
            dynamic,
            input: input.into(),
            page,
            expects,
        };
        let steps = [
            query(false, "All", Some(PageOptions::new().after("x").take(2)), Expects::Holds),
            query(true, "Val::new(All)", None, Expects::Answer(Some("Val::new(1)".into()))),
            query(
                true,
                "Val::new(All)",
                Some(PageOptions::new().take(1)),
                Expects::Rows { row: "Row".into(), rows: vec![None] },
            ),
            query(false, "Mine", None, Expects::Rejection),
        ];
        let written: Vec<String> = steps.iter().map(ToString::to_string).collect();
        assert_eq!(
            written,
            [
                ".query_page_is(Total, All, PageOptions::new().after(\"x\").take(2), /* a check */)",
                ".query(\"Total\", Val::new(All), PageOptions::new(), Check::equals(Val::new(1)))",
                ".query_rows::<Row>(\"Total\", Val::new(All), PageOptions::new().take(1), [/* a check */])",
                ".query_rejected(Total, Mine)",
            ]
        );
    }
}
