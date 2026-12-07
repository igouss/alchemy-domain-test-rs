//! The todo service, which is not event-sourced, behind a driver: the
//! same specs hold of it and of the event-sourced todo list; a spec fails
//! on its store that miscounts, and a verification finds the shortest
//! sequence that shows it, through an invariant and against the model.

mod conformance;
mod invariants;
mod specs;
mod todo_model;
mod walks;

use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::PageOptions;
use alchemy_domain_test::spec::{Probe, Violation};
use todo_service::*;

fn add(id: &str, title: &str) -> AddTodo {
    AddTodo {
        id: id.into(),
        title: title.into(),
    }
}

fn complete(id: &str) -> CompleteTodo {
    CompleteTodo { id: id.into() }
}

fn remove(id: &str) -> RemoveTodo {
    RemoveTodo { id: id.into() }
}

fn at(text: &str) -> Timestamp {
    Timestamp::parse(text).expect("a time")
}

/// A todo as the service answers it, added at `added`.
fn todo(id: &str, title: &str, done: bool, added: Timestamp) -> Todo {
    Todo {
        id: id.into(),
        title: title.into(),
        done,
        added,
    }
}

/// The spec a verification of the store that miscounts reports: a todo
/// added at `added` (with the clock moved there first, if it is not when
/// the clock starts), completed twice, then `ending`.
fn completed_twice(added: &str, ending: &str) -> String {
    let clock = if added == "2026-01-01T00:00:00.000Z" {
        String::new()
    } else {
        format!("\n    .clock(Timestamp::parse({added:?}).unwrap())")
    };
    [
        format!("Spec::new(){clock}"),
        "    .when(AddTodo { id: \"t-1\", title: \"milk\" })".to_string(),
        format!(
            "    .replied(Todo {{ id: \"t-1\", title: \"milk\", done: false, added: {added} }})"
        ),
        "    .when(CompleteTodo { id: \"t-1\" })".to_string(),
        format!(
            "    .replied(Todo {{ id: \"t-1\", title: \"milk\", done: true, added: {added} }})"
        ),
        "    .when(CompleteTodo { id: \"t-1\" })".to_string(),
        format!(
            "    .replied(Todo {{ id: \"t-1\", title: \"milk\", done: true, added: {added} }})"
        ),
        format!("    {ending}"),
    ]
    .join("\n")
}

/// The lines of a spec, as a failure indents them.
fn indented(spec: &str) -> String {
    spec.lines()
        .map(|line| format!("    {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The counts are those of the todos listed: as many open, as many done.
async fn the_counts_add_up(probe: &mut Probe<'_>) -> Result<(), Violation> {
    let mut listed: Vec<Todo> = Vec::new();
    let mut page = PageOptions::new().take(3);
    loop {
        let found = probe.query_page::<Todos>((), page).await?;
        listed.extend(found.entries);
        match found.cursor {
            Some(cursor) => page = PageOptions::new().after(cursor).take(3),
            None => break,
        }
    }
    let done = listed.iter().filter(|todo| todo.done).count();
    let listed = Counts {
        open: i64::try_from(listed.len() - done).map_err(|error| error.to_string())?,
        done: i64::try_from(done).map_err(|error| error.to_string())?,
    };
    let counts = probe.query::<TodoCounts>(()).await?;
    if counts == listed {
        Ok(())
    } else {
        Err(Violation::new(format!(
            "TodoCounts answers {counts:?}, the todos listed are {listed:?}"
        )))
    }
}
