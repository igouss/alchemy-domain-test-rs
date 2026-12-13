//! Verifying the todo service through an invariant it must keep, read
//! through its queries: the shortest sequence that breaks it, as a story.

use super::{completed_twice, the_counts_add_up};
use crate::snapshot::assert_snapshot;
use alchemy_domain_test::driver::AppDriver;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::{Action, Found, Standing};
use todo_service::*;

#[story]
fn actions() -> [Action; 3] {
    [
        act(AddTodo { id: "t-1", title: "milk" }),
        act(CompleteTodo { id: "t-1" }),
        act(RemoveTodo { id: "t-1" }),
    ]
}

const HOLDS: &str = ".holds_as_provided(\"TheCountsAddUp\", /* the check */)";

#[test]
fn the_shortest_sequence_that_breaks_an_invariant_is_a_story() {
    let not = Verify::driver(&AppDriver::<TodoApp>::new(Storage::CountedTable))
        .commands(actions())
        .invariant("TheCountsAddUp", the_counts_add_up)
        .depth(3)
        .walks(0, 0)
        .run()
        .expect_err("the store miscounts a second completion");
    let story = completed_twice("2026-01-01T00:00:00.000Z", HOLDS);
    assert_snapshot!("the_shortest_sequence_that_breaks_an_invariant_is_a_story", not.message());
    let property = &not.report().rules()[0];
    assert_eq!(property.standing(), Standing::Broken);
    let breach = property.breach().expect("broken");
    assert_eq!((breach.commands(), breach.found()), (3, Found::Searched));
    assert_eq!(breach.story().expect("a driver's breach is a story").to_string(), story);

    // The story fails against the store that miscounts, at its last step, and
    // holds of the one that counts when asked.
    let failed = breach
        .story()
        .expect("a driver's breach is a story")
        .outcome_on(&AppDriver::<TodoApp>::new(Storage::CountedTable))
        .expect_err("it miscounts");
    assert_eq!(failed.step(), 7);
    assert_eq!(
        failed.reason(),
        "Holds: TheCountsAddUp does not hold: TodoCounts answers Counts { open: -1, done: 2 }, the todos listed are Counts { open: 0, done: 1 }"
    );
    breach
        .story()
        .expect("a driver's breach is a story")
        .check_on(&AppDriver::<TodoApp>::new(Storage::Table));
}

#[test]
fn no_sequence_of_two_commands_breaks_it() {
    let report = Verify::driver(&AppDriver::<TodoApp>::new(Storage::CountedTable))
        .commands(actions())
        .invariant("TheCountsAddUp", the_counts_add_up)
        .walks(0, 0)
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    assert_snapshot!("no_sequence_of_two_commands_breaks_it", report.to_string());
}

#[test]
fn the_service_and_the_event_sourced_list_keep_it() {
    Verify::driver(&AppDriver::<TodoApp>::new(Storage::Table))
        .commands(actions())
        .invariant("TheCountsAddUp", the_counts_add_up)
        .depth(3)
        .walks(30, 8)
        .check();
    Verify::driver(&InMemory::new(todo_model().unwrap()))
        .commands(actions())
        .invariant("TheCountsAddUp", the_counts_add_up)
        .depth(3)
        .walks(30, 8)
        .check();
}
