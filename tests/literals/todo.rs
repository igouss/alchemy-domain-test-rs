//! The todo service's stories, their values written with bare literals.

use alchemy_domain_test::driver::AppDriver;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::{Page, PageOptions};
use todo_service::*;

#[test]
#[story]
fn a_todo_is_added_once_and_counted() {
    Story::new()
        .when(AddTodo { id: "t-1", title: "milk" })
        .replied(Todo { id: "t-1", title: "milk", done: false, added: START })
        .when(AddTodo { id: "t-1", title: "again" })
        .rejected(AddRejection::AlreadyAdded)
        .query(TodoCounts, (), Counts { open: 1, done: 0 })
        .query_rejected(TodoById, "t-9".to_owned())
        .rejected(NoSuchTodo { id: "t-9" })
        .check_on(&AppDriver::<TodoApp>::new(Storage::Table));
}

#[test]
#[story]
fn todos_are_listed_a_page_at_a_time() {
    Story::new()
        .when(AddTodo { id: "t-3", title: "bread" })
        .when(AddTodo { id: "t-1", title: "milk" })
        .when(AddTodo { id: "t-2", title: "eggs" })
        .query_page(
            Todos,
            (),
            PageOptions::new(),
            Page {
                entries: vec![
                    Todo { id: "t-1", title: "milk", done: false, added: START },
                    Todo { id: "t-2", title: "eggs", done: false, added: START },
                ],
                cursor: Some("t-2"),
            },
        )
        .query_rows(
            Todos,
            (),
            PageOptions::new().after("t-2"),
            [Todo { id: "t-3", title: "bread", done: false, added: START }],
        )
        .check_on(&AppDriver::<TodoApp>::new(Storage::Table));
}

/// A page a story expects prints as the code that makes it, its entries an
/// array, and pasted, it is the same story.
#[test]
#[story]
fn a_page_a_story_expects_pastes_back() {
    let written = Story::new()
        .when(AddTodo { id: "t-1", title: "milk" })
        .when(AddTodo { id: "t-2", title: "eggs" })
        .query_page(
            Todos,
            (),
            PageOptions::new().take(1),
            Page {
                entries: vec![Todo { id: "t-1", title: "milk", done: false, added: START }],
                cursor: Some("t-1"),
            },
        );
    let printed = written.to_string();
    assert_eq!(
        printed,
        [
            "Story::new()",
            "    .when(AddTodo { id: \"t-1\", title: \"milk\" })",
            "    .when(AddTodo { id: \"t-2\", title: \"eggs\" })",
            "    .query_page(Todos, (), PageOptions::new().take(1), Page { entries: [Todo { id: \"t-1\", title: \"milk\", done: false, added: \"2026-01-01T00:00:00.000Z\" }], cursor: Some(\"t-1\") })",
        ]
        .join("\n")
    );
    let pasted = Story::new()
        .when(AddTodo { id: "t-1", title: "milk" })
        .when(AddTodo { id: "t-2", title: "eggs" })
        .query_page(
            Todos,
            (),
            PageOptions::new().take(1),
            Page {
                entries: [Todo {
                    id: "t-1",
                    title: "milk",
                    done: false,
                    added: "2026-01-01T00:00:00.000Z",
                }],
                cursor: Some("t-1"),
            },
        );
    assert_eq!(pasted.to_string(), printed);
    pasted.check_on(&AppDriver::<TodoApp>::new(Storage::Table));
}
