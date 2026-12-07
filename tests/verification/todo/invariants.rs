//! Verifying the todo service through an invariant it must keep, read
//! through its queries: the shortest sequence that breaks it, as a story.

use super::todo_model::todo_model;
use super::{completed_twice, indented, the_counts_add_up};
use alchemy_domain_test::driver::AppDriver;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::{Action, Found, Held};
use todo_service::*;

#[story]
fn actions() -> [Action; 3] {
    [
        act(AddTodo { id: "t-1", title: "milk" }),
        act(CompleteTodo { id: "t-1" }),
        act(RemoveTodo { id: "t-1" }),
    ]
}

const HOLDS: &str = ".holds(\"TheCountsAddUp\", /* the check */)";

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
    assert_eq!(
        not.message,
        [
            "TheCountsAddUp (invariant) is broken: TodoCounts answers Counts { open: -1, done: 2 }, the todos listed are Counts { open: 0, done: 1 }",
            "  The shortest sequence found that breaks it (3 commands: every shorter sequence was run), as a story:",
            &indented(&story),
            "",
            "  ✗ TheCountsAddUp (invariant): broken, looked at 141 times",
            "  ✓ the system never dies: checked, looked at 243 times",
            "  39 sequences run: every sequence of up to 3 commands, and no walks",
        ]
        .join("\n")
    );
    let property = &not.report.properties[0];
    assert_eq!(property.held, Held::Broken);
    let breach = property.breach.as_ref().expect("broken");
    assert_eq!((breach.commands, breach.found), (3, Found::Searched));
    assert_eq!(breach.story.to_string(), story);

    // The story fails against the store that miscounts, at its last step, and
    // holds of the one that counts when asked.
    let failed = (breach.story)
        .outcome_on(&AppDriver::<TodoApp>::new(Storage::CountedTable))
        .expect_err("it miscounts");
    assert_eq!(failed.step(), 7);
    assert_eq!(
        failed.reason(),
        "Holds: TheCountsAddUp does not hold: TodoCounts answers Counts { open: -1, done: 2 }, the todos listed are Counts { open: 0, done: 1 }"
    );
    breach.story.check_on(&AppDriver::<TodoApp>::new(Storage::Table));
}

#[test]
fn no_sequence_of_two_commands_breaks_it() {
    let report = Verify::driver(&AppDriver::<TodoApp>::new(Storage::CountedTable))
        .commands(actions())
        .invariant("TheCountsAddUp", the_counts_add_up)
        .walks(0, 0)
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    assert_eq!(
        report.to_string(),
        [
            "  ✓ TheCountsAddUp (invariant): checked, looked at 33 times",
            "  ✓ the system never dies: checked, looked at 54 times",
            "  12 sequences run: every sequence of up to 2 commands, and no walks",
        ]
        .join("\n")
    );
}

#[test]
fn the_service_and_the_event_sourced_list_keep_it() {
    Verify::driver(&AppDriver::<TodoApp>::new(Storage::Table))
        .commands(actions())
        .invariant("TheCountsAddUp", the_counts_add_up)
        .depth(3)
        .walks(30, 8)
        .check();
    Verify::driver(&InMemory::new(todo_model()))
        .commands(actions())
        .invariant("TheCountsAddUp", the_counts_add_up)
        .depth(3)
        .walks(30, 8)
        .check();
}
