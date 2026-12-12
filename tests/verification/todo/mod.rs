//! The todo service, which is not event-sourced, holds the same stories as the event-sourced
//! todo list; verification finds the shortest sequence that shows its store miscounting.

mod conformance;
mod invariants;
mod specs;
mod walks;

use alchemy_domain_test::context::CarriesFor;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::PageOptions;
use alchemy_domain_test::story::{Probe, Violation};
use todo_service::*;

fn at(text: &str) -> Timestamp {
    Timestamp::parse(text).expect("a time")
}

/// The story a verification of the store that miscounts reports: a todo
/// added at `added` (with the clock moved there first, if it is not when
/// the clock starts), completed twice, then `ending`.
#[story]
fn completed_twice(added: &str, ending: &str) -> String {
    let clock = if added == "2026-01-01T00:00:00.000Z" {
        String::new()
    } else {
        format!("\n    .clock({added:?})")
    };
    [
        format!("Story::new(){clock}"),
        "    .when(AddTodo { id: \"t-1\", title: \"milk\" })".to_string(),
        format!(
            "    .replied(Todo {{ id: \"t-1\", title: \"milk\", done: false, added: {added:?} }})"
        ),
        "    .when(CompleteTodo { id: \"t-1\" })".to_string(),
        format!(
            "    .replied(Todo {{ id: \"t-1\", title: \"milk\", done: true, added: {added:?} }})"
        ),
        "    .when(CompleteTodo { id: \"t-1\" })".to_string(),
        format!(
            "    .replied(Todo {{ id: \"t-1\", title: \"milk\", done: true, added: {added:?} }})"
        ),
        format!("    {ending}"),
    ]
    .join("\n")
}

/// The counts are those of the todos listed: as many open, as many done. An
/// invariant checks it, and so does the story its counterexample prints.
async fn the_counts_add_up<X>(probe: &mut Probe<'_, X>) -> Result<(), Violation>
where
    X: CarriesFor<(), Todos> + CarriesFor<(), TodoCounts>,
{
    let mut listed: Vec<Todo> = Vec::new();
    let mut page = PageOptions::new().take(3);
    loop {
        let found = probe.query_page(Todos, (), page).await?;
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
    let counts = probe.query(TodoCounts, ()).await?;
    if counts == listed {
        Ok(())
    } else {
        Err(Violation::new(format!(
            "TodoCounts answers {counts:?}, the todos listed are {listed:?}"
        )))
    }
}
