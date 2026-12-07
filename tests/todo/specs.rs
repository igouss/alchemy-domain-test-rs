//! The same stories, against the todo service and the event-sourced todo
//! list; and how one reads when it fails, against the store that miscounts.

use super::todo_model::todo_model;
use super::{START, add, at, complete, remove, the_counts_add_up, todo};
use alchemy_domain_test::driver::AppDriver;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::{Page, PageOptions};
use std::time::Duration;
use todo_service::*;

fn a_todo_is_added_at_the_time_and_completed() -> Story {
    Story::new()
        .clock("2026-03-01T09:00:00Z")
        .when(add("t-1", "milk"))
        .replied(todo("t-1", "milk", false, at("2026-03-01T09:00:00Z")))
        .when(add("t-1", "again"))
        .rejected(AddRejection::AlreadyAdded)
        .when(add("t-2", ""))
        .rejected(AddRejection::EmptyTitle)
        .advance(Duration::from_secs(60))
        .when(complete("t-1"))
        .replied(todo("t-1", "milk", true, at("2026-03-01T09:00:00Z")))
        .query(TodoById, "t-1", todo("t-1", "milk", true, at("2026-03-01T09:00:00Z")))
        .query_rejected(TodoById, "t-9")
        .rejected(NoSuchTodo { id: "t-9".into() })
}

fn todos_are_listed_a_page_at_a_time() -> Story {
    Story::new()
        .when(add("t-3", "bread"))
        .when(add("t-1", "milk"))
        .when(add("t-2", "eggs"))
        .query_page(
            Todos,
            (),
            PageOptions::new(),
            Page {
                entries: vec![todo("t-1", "milk", false, START), todo("t-2", "eggs", false, START)],
                cursor: Some("t-2".into()),
            },
        )
        .query_rows(
            Todos,
            (),
            PageOptions::new().after("t-2"),
            [todo("t-3", "bread", false, START)],
        )
        .query_page_is(Todos, (), PageOptions::new().take(10), |page| {
            (page.entries.len() == 3)
                .then_some(())
                .ok_or_else(|| format!("{} todos on a page of at most 3", page.entries.len()))
        })
}

fn a_removed_todo_is_gone() -> Story {
    Story::new()
        .when(add("t-1", "milk"))
        .when(remove("t-1"))
        .replied(())
        .when(remove("t-1"))
        .rejected(NoSuchTodo { id: "t-1".into() })
        .query(TodoCounts, (), Counts { open: 0, done: 0 })
        .holds("TheCountsAddUp", the_counts_add_up)
}

fn completing_twice_changes_nothing() -> Story {
    Story::new()
        .when(add("t-1", "milk"))
        .when(add("t-2", "eggs"))
        .when(complete("t-1"))
        .replied(todo("t-1", "milk", true, START))
        .when(complete("t-1"))
        .replied(todo("t-1", "milk", true, START))
        .query(TodoCounts, (), Counts { open: 1, done: 1 })
        .holds("TheCountsAddUp", the_counts_add_up)
}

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
    let model = InMemory::new(todo_model());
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
    assert_eq!(
        failed.to_string(),
        [
            "Query: TodoCounts(())",
            "  expected Counts { open: 1, done: 1 }",
            "  actual   Counts { open: 0, done: 2 }",
            "",
            "  ✓ 1 When       AddTodo { id: \"t-1\", title: \"milk\" }",
            "  ✓ 2 When       AddTodo { id: \"t-2\", title: \"eggs\" }",
            "  ✓ 3 When       CompleteTodo { id: \"t-1\" }",
            "  ✓ 4 Replied    Todo { id: \"t-1\", title: \"milk\", done: true, added: 2026-01-01T00:00:00.000Z }",
            "  ✓ 5 When       CompleteTodo { id: \"t-1\" }",
            "  ✓ 6 Replied    Todo { id: \"t-1\", title: \"milk\", done: true, added: 2026-01-01T00:00:00.000Z }",
            "  ✗ 7 Query      TodoCounts(()): expected Counts { open: 1, done: 1 }",
            "                                 got      Counts { open: 0, done: 2 }",
            "    8 Holds      TheCountsAddUp",
        ]
        .join("\n")
    );
}
