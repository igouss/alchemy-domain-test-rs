//! A counterexample a random walk finds is shrunk to a shortest one before
//! it is reported.

use super::{completed_twice, indented, the_counts_add_up};
use alchemy_domain_test::driver::AppDriver;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::{Action, DriverReport, Found, NotVerified};
use todo_service::*;

#[story]
fn actions() -> [Action; 5] {
    [
        act(AddTodo { id: "t-1", title: "milk" }),
        act(AddTodo { id: "t-2", title: "eggs" }),
        act(CompleteTodo { id: "t-1" }),
        act(RemoveTodo { id: "t-1" }),
        act(CompleteTodo { id: "t-2" }),
    ]
}

/// No sequence of two commands breaks it: only the walks can.
fn walked(seed: u64) -> NotVerified<DriverReport> {
    Verify::driver(&AppDriver::<TodoApp>::new(Storage::CountedTable))
        .commands(actions())
        .invariant("TheCountsAddUp", the_counts_add_up)
        .depth(2)
        .walks(20, 10)
        .seed(seed)
        .run()
        .expect_err("a walk completes a todo twice")
}

#[test]
fn a_walk_finds_a_longer_sequence_and_it_is_shrunk() {
    let not = walked(7);
    let story =
        completed_twice("2026-01-01T00:00:00.000Z", ".holds(\"TheCountsAddUp\", /* the check */)");
    assert_eq!(
        not.message,
        [
            "TheCountsAddUp (invariant) is broken: TodoCounts answers Counts { open: -1, done: 2 }, the todos listed are Counts { open: 0, done: 1 }",
            "  The shortest sequence found that breaks it (3 commands: shrunk from the 8 after which walk 1 broke it), as a story:",
            &indented(&story),
            "",
            "  ✗ TheCountsAddUp (invariant): broken, looked at 303 times",
            "  ✓ the system never dies: checked, looked at 581 times",
            "  50 sequences run: every sequence of up to 2 commands, and 20 walks of 10 commands (seed 7); 11 more to shrink what the walks found",
        ]
        .join("\n")
    );
    let breach = (not.report.properties[0].breach.as_ref()).expect("broken");
    assert_eq!((breach.commands, breach.found), (3, Found::Walk { walk: 1, commands: 8 }));
    // As short as the shortest: no sequence of two commands breaks it, and
    // the one of three the search finds is this one.
    assert_eq!(breach.story.to_string(), story);
}
