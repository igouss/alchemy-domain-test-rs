//! The todo service's page, its entries written as an array literal.

use alchemy_domain_test::driver::AppDriver;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::{Page, PageOptions};
use todo_service::*;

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
