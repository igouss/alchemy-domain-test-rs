//! A story, written back as the steps that make it: what a report or a
//! counterexample prints for a user to paste. Values are as the dialect
//! shows them (their `Debug` form in Rust), as a verification prints a
//! story's: a value may need writing as Rust (`.into()` on a string, say),
//! a redacted one is never printed, a check the story's code holds is a
//! comment, and so is a step that looks inside the model: its line in a report.

use crate::dynamic::{Advance, ClockAt, Key, ServiceKey, Val};
use crate::query::PageOptions;
use crate::story::{Check, Dialect, ScriptStep};

use super::{Expecting, QueryStep, Step};

/// The story, one step a line: `Story::new()` and its steps, or `dynamic`
/// (how a dynamic story of it starts) when a step names a block of a system
/// defined at run time.
pub(super) fn render(steps: &[Step], dynamic: &str, dialect: &dyn Dialect) -> String {
    let head = if steps.iter().all(is_typed) { "Story::new()" } else { dynamic };
    std::iter::once(head.to_string())
        .chain(steps.iter().map(|step| format!("    {}", line(step, dialect))))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether every block the step names is named by its Rust type: a typed
/// story's step, rather than one of a system defined at run time.
fn is_typed(step: &Step) -> bool {
    let key = match step {
        Step::When { command, .. } => &command.key,
        Step::Query(step) => &step.query,
        Step::Provide { key, .. } | Step::ProvideWith { key, .. } => {
            return matches!(key, ServiceKey::Type(_));
        }
        Step::Given { stream, .. }
        | Step::Then { stream, .. }
        | Step::State { stream, .. }
        | Step::Revise { stream, .. } => &stream.key,
        Step::View { view, .. } | Step::Emitted { view, .. } => view,
        Step::Start { saga, .. } | Step::Signal { saga, .. } | Step::Saga { saga, .. } => saga,
        _ => return true,
    };
    key.ty.is_some()
}

/// One step, as the story is written.
fn line(step: &Step, dialect: &dyn Dialect) -> String {
    let show = |value: &Val| dialect.show(value);
    match step {
        Step::When { command, command_id: None } => format!(".when({})", show(&command.command)),
        Step::When { command, command_id: Some(id) } => {
            format!(".when_as({id:?}, {})", show(&command.command))
        }
        Step::Replied { reply } => format!(".replied({})", show(reply)),
        Step::Rejected { rejection } => format!(".rejected({})", show(rejection)),
        Step::Query(query) => asked(query, dialect),
        Step::Provide { service, key, shown, .. } => match key {
            ServiceKey::Type(_) => format!(".provide({shown:?})"),
            ServiceKey::Named(_) => format!(".provide({service:?}, {shown:?})"),
        },
        Step::Clock { at } => match at {
            ClockAt::At(at) => ScriptStep::Clock(*at).to_string(),
            ClockAt::Invalid(text) => format!(".clock(ClockAt::Invalid({text:?}.to_string()))"),
        },
        Step::Advance { by } => match by {
            Advance::By(by) => format!(".advance(Duration::from_millis({}))", by.as_millis()),
            Advance::Back(by) => format!(".advance(Advance::millis(-{}))", by.as_millis()),
            Advance::Invalid(text) => format!(".advance(Advance::Invalid({text:?}.to_string()))"),
        },
        Step::Holds { name, .. } => format!(".holds({:?}, /* the check */)", name.as_str()),
        inside => format!("// {} {}", inside.kind(), inside.describe(dialect)),
    }
}

/// A query step: a typed story's method on the query's type, or a dynamic
/// story's on its name, which always names a page.
fn asked(step: &QueryStep, dialect: &dyn Dialect) -> String {
    let input = dialect.show(&step.input);
    let typed = step.query.ty.is_some();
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
            args.push(format!("[{}]", rows.join(", ")));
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

/// `.method::<Query>(args)` for a typed query, `.method("Query", args)` for a named one.
fn call(query: &Key, typed: bool, method: &str, args: &[String]) -> String {
    if typed {
        format!(".{method}::<{}>({})", query.name(), args.join(", "))
    } else {
        let mut named = vec![format!("{:?}", query.name().as_str())];
        named.extend_from_slice(args);
        format!(".{method}({})", named.join(", "))
    }
}

/// What a check expects: its value or pattern (a typed story's), wrapped
/// in a `Check` for a dynamic story; a check the code holds is a comment.
fn expected(check: &Check, typed: bool, dialect: &dyn Dialect) -> String {
    if !check.shows_expected() {
        "/* a check */".to_string()
    } else if typed {
        check.show(dialect)
    } else {
        format!("Check::equals({})", check.show(dialect))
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
