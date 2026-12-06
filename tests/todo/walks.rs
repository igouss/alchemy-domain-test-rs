//! A counterexample a random walk finds is shrunk to a shortest one before
//! it is reported; and the same seed gives the same report.

use super::{add, complete, completed_twice, indented, remove, the_counts_add_up};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::{Action, DriverNotVerified, Found};
use todo_service::*;

fn actions() -> [Action; 5] {
    [
        act(add("t-1", "milk")),
        act(add("t-2", "eggs")),
        act(complete("t-1")),
        act(remove("t-1")),
        act(complete("t-2")),
    ]
}

/// No sequence of two commands breaks it: only the walks can.
fn walked(seed: u64) -> DriverNotVerified {
    Verify::driver(&counted_todo_service())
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
    let spec = completed_twice(
        "2026-01-01T00:00:00.000Z",
        ".holds(\"TheCountsAddUp\", /* the check */)",
    );
    assert_eq!(
        not.message,
        [
            "TheCountsAddUp (invariant) is broken: TodoCounts answers Counts { open: -1, done: 2 }, the todos listed are Counts { open: 0, done: 1 }",
            "  The shortest sequence found that breaks it (3 commands: shrunk from the 8 after which walk 1 broke it), as a spec:",
            &indented(&spec),
            "",
            "  ✗ TheCountsAddUp (invariant): broken, looked at 303 times",
            "  ✓ the system never dies: checked, looked at 581 times",
            "  50 sequences run: every sequence of up to 2 commands, and 20 walks of 10 commands (seed 7); 11 more to shrink what the walks found",
        ]
        .join("\n")
    );
    let breach = (not.report.properties[0].breach.as_ref()).expect("broken");
    assert_eq!(
        (breach.commands, breach.found),
        (
            3,
            Found::Walk {
                walk: 1,
                commands: 8
            }
        )
    );
    // As short as the shortest: no sequence of two commands breaks it, and
    // the one of three the search finds is this one.
    assert_eq!(breach.spec.to_string(), spec);
}

#[test]
fn the_same_seed_gives_the_same_report() {
    assert_eq!(walked(7).message, walked(7).message);
    assert_eq!(walked(11).message, walked(11).message);
}
