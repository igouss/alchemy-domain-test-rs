//! A story, written back as the steps that make it: a typed story's, or a
//! dynamic one's (its values each a `Val::new(..)`), which paste into a
//! `#[story]` and run. Values are as the dialect shows them (their `Debug`
//! form in Rust); a redacted one is never printed, and a check the story's
//! code holds is a comment. A step of a typed story that a story `Verify`
//! prints has (a `when`, a `then` of events, a call, an answer) is written by the
//! one printer of both, [`ScriptStep`]: a printed story, pasted, writes
//! itself back as it printed. Every other step that looks inside the model
//! is a comment: its line in a report.

use crate::dynamic::{Advance, ClockAt, Key, ServiceKey, Val};
use crate::message::Exit;
use crate::query::PageOptions;
use crate::story::{Check, Dialect, ScriptStep};

use super::script::written_lines;
use super::{Expecting, QueryStep, Step};
use std::time::Duration;

/// The story, one step a line: `Story::new()` and its steps, or `dynamic`
/// (how a dynamic story of it starts) when a step names a block of a system
/// defined at run time.
pub(super) fn render(steps: &[Step], dynamic: &str, dialect: &dyn Dialect) -> String {
    let typed = steps.iter().all(is_typed);
    let head = if typed { "Story::new()" } else { dynamic };
    let mut lines = Vec::new();
    let mut steps = steps.iter().peekable();
    while let Some(step) = steps.next() {
        let refused = steps.next_if(|next| typed && is_rejection(step, next));
        lines.push(match (step, refused) {
            (Step::When { command, .. }, Some(Step::Rejected { rejection })) => {
                let command = dialect.show(&command.command);
                ScriptStep::Rejected { command, rejection: dialect.show(rejection) }.to_string()
            }
            _ => line(step, typed, dialect),
        });
    }
    written_lines(head, lines.into_iter(), "").collect::<Vec<_>>().join("\n")
}

/// Whether `next` is the rejection of the command `step` sends, as a story `Verify` prints has.
fn is_rejection(step: &Step, next: &Step) -> bool {
    matches!((step, next), (Step::When { command_id: None, .. }, Step::Rejected { .. }))
}

/// Whether a typed story writes the step: every block it names is named by
/// its Rust type, rather than one of a system defined at run time, and it
/// moves the clock as a typed story does (forward, by a `Duration`).
fn is_typed(step: &Step) -> bool {
    let key = match step {
        Step::When { command, .. } => &command.key,
        Step::Query(step) => &step.query,
        Step::Read(step) => step.read.of(),
        Step::Provide { key, .. } | Step::ProvideWith { key, .. } => {
            return matches!(key, ServiceKey::Type(_));
        }
        Step::Given { stream, .. }
        | Step::Then { stream, .. }
        | Step::State { stream, .. }
        | Step::Revise { stream, .. } => &stream.key,
        Step::View { view, .. } | Step::Emitted { view, .. } => view,
        Step::Start { saga, .. } | Step::Signal { saga, .. } | Step::Saga { saga, .. } => saga,
        Step::Advance { by } => return matches!(by, Advance::By(_)),
        Step::Call { op, .. } | Step::Answer { op, .. } | Step::Returned { op, .. } => {
            return op.is_typed();
        }
        _ => return true,
    };
    key.ty.is_some()
}

/// The step as a story `Verify` prints writes it, when it is one such a story has.
fn printed(step: &Step, typed: bool, dialect: &dyn Dialect) -> Option<ScriptStep> {
    let show = |value: &Val| dialect.show(value);
    Some(match step {
        Step::Clock { at: ClockAt::At(at) } => ScriptStep::Clock(*at),
        _ if !typed => return None,
        Step::When { command, command_id: None } => ScriptStep::When(show(&command.command)),
        Step::Provide { key: ServiceKey::Type(_), shown, .. } => {
            ScriptStep::Provide(format!("{shown:?}"))
        }
        Step::Then { stream, events } => ScriptStep::Then {
            aggregate: stream.aggregate().to_string(),
            target: stream.stream.key().to_string(),
            events: events.ungrouped()?.into_iter().map(show).collect(),
        },
        Step::Call { op, args: Some(args), .. } => {
            ScriptStep::Call { operation: op.operation.shown.to_string(), args: show(args) }
        }
        Step::Answer { op, answer } if op.tag.is_none() => ScriptStep::Answer {
            operation: op.operation.shown.to_string(),
            answer: match answer {
                Exit::Success(value) => Ok(show(value)),
                Exit::Failure(error) => Err(show(error)),
                Exit::Die(_) => return None,
            },
        },
        _ => return None,
    })
}

/// One step, as a typed story or a dynamic one is written.
fn line(step: &Step, typed: bool, dialect: &dyn Dialect) -> String {
    if let Some(printed) = printed(step, typed, dialect) {
        return printed.to_string();
    }
    let show = |value: &Val| written(value, typed, dialect);
    match step {
        Step::When { command, command_id: None } => format!(".when({})", show(&command.command)),
        Step::When { command, command_id: Some(id) } => {
            format!(".when_as({id:?}, {})", show(&command.command))
        }
        Step::Replied { reply } => format!(".replied({})", show(reply)),
        Step::Rejected { rejection } => format!(".rejected({})", show(rejection)),
        Step::Query(query) => asked(query, typed, dialect),
        Step::Provide { service, key, shown, .. } => match key {
            ServiceKey::Type(_) => format!(".provide({shown:?})"),
            ServiceKey::Named(_) => format!(".provide({service:?}, {shown:?})"),
        },
        Step::Clock { at: ClockAt::Invalid(text) } => format!(".clock({text:?})"),
        Step::Advance { by } => match by {
            Advance::By(by) => format!(".advance({})", duration(*by)),
            Advance::Back(by) => format!(".advance(Advance::Back({}))", duration(*by)),
            Advance::Invalid(text) => format!(".advance(Advance::Invalid({text:?}))"),
        },
        Step::Holds { name, .. } => format!(".holds({:?}, /* the check */)", name.as_str()),
        inside => format!("// {} {}", inside.kind(), inside.describe(dialect)),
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

/// A value: as the dialect shows it in a typed story, and a `Val` of it in
/// a dynamic one.
fn written(value: &Val, typed: bool, dialect: &dyn Dialect) -> String {
    let shown = dialect.show(value);
    if typed { shown } else { format!("Val::new({shown})") }
}

/// A query step: a typed story's, naming the query by its value, or a
/// dynamic story's, naming it by its name and always a page.
fn asked(step: &QueryStep, typed: bool, dialect: &dyn Dialect) -> String {
    let input = written(&step.input, typed, dialect);
    let page = match (&step.page, typed) {
        (Some(page), _) => Some(page.clone()),
        (None, true) => None,
        (None, false) => Some(PageOptions::new()),
    };
    let paged = page.is_some();
    let mut args = vec![input];
    if let Some(page) = &page {
        args.push(page_options(page));
    }
    let method = match &step.expecting {
        Expecting::Answer(check) => {
            args.push(expected(check, typed, dialect));
            if paged && typed { "query_page" } else { "query" }.to_string()
        }
        Expecting::Rows { row, checks } => {
            let rows: Vec<String> =
                checks.iter().map(|check| expected(check, typed, dialect)).collect();
            args.push(if rows.is_empty() && typed {
                format!("[] as [{row}; 0]")
            } else {
                format!("[{}]", rows.join(", "))
            });
            if typed { "query_rows".to_string() } else { format!("query_rows::<{row}>") }
        }
        Expecting::Holds => {
            args.push("/* a check */".to_string());
            if paged && typed { "query_page_is" } else { "query_is" }.to_string()
        }
        Expecting::Rejection => {
            if paged && typed { "query_page_rejected" } else { "query_rejected" }.to_string()
        }
    };
    call(&step.query, typed, &method, &args)
}

/// `.method(Query, args)` for a typed query, `.method("Query", args)` for a named one.
fn call(query: &Key, typed: bool, method: &str, args: &[String]) -> String {
    let query =
        if typed { query.name().to_string() } else { format!("{:?}", query.name().as_str()) };
    format!(".{method}({query}, {})", args.join(", "))
}

/// What a check expects: its value or pattern (a typed story's), a
/// `Check` of a `Val` of it for a dynamic story; a check the code holds is a comment.
fn expected(check: &Check, typed: bool, dialect: &dyn Dialect) -> String {
    if !check.shows_expected() {
        "/* a check */".to_string()
    } else if typed {
        check.show(dialect)
    } else {
        format!("Check::equals(Val::new({}))", check.show(dialect))
    }
}

/// Page options, as they are built.
fn page_options(page: &PageOptions) -> String {
    let mut built = vec!["PageOptions::new()".to_string()];
    if let Some(after) = &page.after {
        built.push(format!(".after({after:?})"));
    }
    if let Some(take) = page.take {
        built.push(format!(".take({take})"));
    }
    built.concat()
}
