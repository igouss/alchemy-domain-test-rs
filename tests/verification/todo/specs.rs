//! The same stories, against the todo service and the event-sourced todo
//! list; and how one reads when it fails, against the store that miscounts.

use super::{START, the_counts_add_up};
use crate::snapshot::assert_snapshot;
use alchemy_domain_test::driver::AppDriver;
use alchemy_domain_test::query::{Page, PageOptions};
use alchemy_domain_test::story::Violation;
use alchemy_domain_test::{InMemory, Story, story};
use std::time::Duration;
use todo_service::*;

#[story]
fn a_todo_is_added_at_the_time_and_completed() -> Story {
    Story::new()
        .clock("2026-03-01T09:00:00Z")
        .when(AddTodo { id: "t-1", title: "milk" })
        .replied(Todo { id: "t-1", title: "milk", done: false, added: "2026-03-01T09:00:00Z" })
        .when(AddTodo { id: "t-1", title: "again" })
        .rejected(AddRejection::AlreadyAdded)
        .when(AddTodo { id: "t-2", title: "" })
        .rejected(AddRejection::EmptyTitle)
        .advance(Duration::from_secs(60))
        .when(CompleteTodo { id: "t-1" })
        .replied(Todo { id: "t-1", title: "milk", done: true, added: "2026-03-01T09:00:00Z" })
        .query(
            TodoById,
            "t-1",
            Todo { id: "t-1", title: "milk", done: true, added: "2026-03-01T09:00:00Z" },
        )
        .query_rejected(TodoById, "t-9")
        .rejected(NoSuchTodo { id: "t-9" })
}

#[story]
fn todos_are_listed_a_page_at_a_time() -> Story {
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
        .query_page_is(Todos, (), PageOptions::new().take(10), |page| {
            (page.entries.len() == 3).then_some(()).ok_or_else(|| {
                Violation::new(format!("{} todos on a page of at most 3", page.entries.len()))
            })
        })
}

#[story]
fn a_removed_todo_is_gone() -> Story {
    Story::new()
        .when(AddTodo { id: "t-1", title: "milk" })
        .when(RemoveTodo { id: "t-1" })
        .replied(())
        .when(RemoveTodo { id: "t-1" })
        .rejected(NoSuchTodo { id: "t-1" })
        .query(TodoCounts, (), Counts { open: 0, done: 0 })
        .holds_as_provided("TheCountsAddUp", the_counts_add_up)
}

#[story]
fn completing_twice_changes_nothing() -> Story {
    Story::new()
        .when(AddTodo { id: "t-1", title: "milk" })
        .when(AddTodo { id: "t-2", title: "eggs" })
        .when(CompleteTodo { id: "t-1" })
        .replied(Todo { id: "t-1", title: "milk", done: true, added: START })
        .when(CompleteTodo { id: "t-1" })
        .replied(Todo { id: "t-1", title: "milk", done: true, added: START })
        .query(TodoCounts, (), Counts { open: 1, done: 1 })
        .holds_as_provided("TheCountsAddUp", the_counts_add_up)
}

#[story]
fn every_story() -> [Story; 4] {
    [
        a_todo_is_added_at_the_time_and_completed(),
        todos_are_listed_a_page_at_a_time(),
        a_removed_todo_is_gone(),
        completing_twice_changes_nothing(),
    ]
}

#[test]
fn the_todo_service_holds_every_story() {
    let service = AppDriver::<TodoApp>::new(Storage::Table);
    for story in every_story() {
        story.check_on(&service);
    }
}

#[test]
fn the_event_sourced_todo_list_holds_the_same_stories() {
    let model = InMemory::new(todo_model().unwrap());
    for story in every_story() {
        story.check_on(&model);
    }
}

#[test]
fn the_store_that_miscounts_fails_one_and_says_where() {
    let counted = AppDriver::<TodoApp>::new(Storage::CountedTable);
    a_todo_is_added_at_the_time_and_completed().check_on(&counted);
    todos_are_listed_a_page_at_a_time().check_on(&counted);
    a_removed_todo_is_gone().check_on(&counted);
    let failed = completing_twice_changes_nothing()
        .outcome_on(&counted)
        .expect_err("it counts the second completion");
    assert_snapshot!("the_store_that_miscounts_fails_one_and_says_where", failed.to_string());
}
