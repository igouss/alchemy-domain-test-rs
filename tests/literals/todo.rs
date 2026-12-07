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
