//! A spec, written back as the steps that make it: what a report or a
//! counterexample prints for a user to paste. Values are as the dialect
//! shows them (their `Debug` form in Rust), as a verification prints a
//! story's: a value may need writing as Rust (`.into()` on a string, say),
//! a redacted one is never printed, and a check the spec's code holds is
//! a comment.

use crate::driver::QueryRef;
use crate::dynamic::{Advance, ClockAt, Key, ServiceKey, Val};
use crate::query::PageOptions;
use crate::story::{Check, Dialect};
use crate::time::Timestamp;
use std::fmt::Debug;

use super::step::{Expecting, QueryStep, SpecStep};

/// The spec, one step a line: `Spec::new()` and its steps, or
/// `DynSpec::new()` when a step names a block of a system defined at run time.
pub(super) fn render(steps: &[SpecStep], dialect: &dyn Dialect) -> String {
    let head = if steps.iter().all(SpecStep::is_typed) {
        "Spec::new()"
    } else {
        "DynSpec::new()"
    };
    std::iter::once(head.to_string())
        .chain(
            steps
                .iter()
                .map(|step| format!("    {}", line(step, dialect))),
        )
        .collect::<Vec<_>>()
        .join("\n")
}

/// One step, as the spec is written.
fn line(step: &SpecStep, dialect: &dyn Dialect) -> String {
    let show = |value: &Val| dialect.show(value);
    match step {
        SpecStep::Setup { value, .. } => format!(".setup({})", show(value)),
        SpecStep::When { value, .. } => format!(".when({})", show(value)),
        SpecStep::Replied { reply } => format!(".replied({})", show(reply)),
        SpecStep::Rejected { rejection } => format!(".rejected({})", show(rejection)),
        SpecStep::Query(query) => asked(query, dialect),
        SpecStep::Provide {
            service,
            key,
            shown,
            ..
        } => match key {
            ServiceKey::Type(_) => format!(".provide({})", dialect.show(&**shown)),
            ServiceKey::Named(_) => format!(".provide({service:?}, {})", dialect.show(&**shown)),
        },
        SpecStep::Clock { at } => match at {
            ClockAt::At(at) => clock_step(*at),
            ClockAt::Invalid(text) => format!(".clock(ClockAt::Invalid({text:?}.to_string()))"),
        },
        SpecStep::Advance { by } => match by {
            Advance::By(by) => format!(".advance(Duration::from_millis({}))", by.as_millis()),
            Advance::Back(by) => format!(".advance(Advance::millis(-{}))", by.as_millis()),
            Advance::Invalid(text) => format!(".advance(Advance::Invalid({text:?}.to_string()))"),
        },
        SpecStep::Holds { name, .. } => format!(".holds({:?}, /* the check */)", name.as_str()),
    }
}

/// A step that sets the clock to `at`, as a spec or a story is written:
/// shared with a verification's counterexample, and a prover's.
#[must_use]
pub fn clock_step(at: Timestamp) -> String {
    format!(".clock(Timestamp::parse({:?}).unwrap())", at.to_iso())
}

/// A query step: a typed spec's method on the query's type, or a dynamic
/// spec's on its name, which always names a page.
fn asked(step: &QueryStep, dialect: &dyn Dialect) -> String {
    let input = dialect.show(&step.input);
    let typed = matches!(step.query.key, Key::Type(_));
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
            if paged && typed {
                "query_page"
            } else {
                "query"
            }
            .to_string()
        }
        Expecting::Rows { row, checks } => {
            let rows: Vec<String> = checks
                .iter()
                .map(|check| expected(check, typed, dialect))
                .collect();
            args.push(format!("[{}]", rows.join(", ")));
            if typed {
                "query_rows".to_string()
            } else {
                format!("query_rows::<{row}>")
            }
        }
        Expecting::Holds => {
            args.push("/* a check */".to_string());
            if paged && typed {
                "query_page_is"
            } else {
                "query_is"
            }
            .to_string()
        }
        Expecting::Rejection => if paged && typed {
            "query_page_rejected"
        } else {
            "query_rejected"
        }
        .to_string(),
    };
    call(&step.query, typed, &method, &args)
}

/// `.method::<Query>(args)` for a typed query, `.method("Query", args)` for a named one.
fn call(query: &QueryRef, typed: bool, method: &str, args: &[String]) -> String {
    if typed {
        format!(".{method}::<{}>({})", query.name(), args.join(", "))
    } else {
        let mut named = vec![format!("{:?}", query.name().as_str())];
        named.extend_from_slice(args);
        format!(".{method}({})", named.join(", "))
    }
}

/// What a check expects: its value or pattern (a typed spec's), wrapped
/// in a `Check` for a dynamic spec; a check the code holds is a comment.
fn expected(check: &Check, typed: bool, dialect: &dyn Dialect) -> String {
    let shown: &dyn Debug = check.shown();
    if !check.shows_expected() {
        "/* a check */".to_string()
    } else if typed {
        dialect.show(shown)
    } else {
        format!("Check::equals({})", dialect.show(shown))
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
