//! A counterexample a random walk finds is shrunk to a shortest one before
//! it is reported.

use super::{completed_twice, the_counts_add_up};
use crate::snapshot::assert_snapshot;
use alchemy_domain_test::driver::AppDriver;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::{Action, Found, NotVerified};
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
fn walked(seed: u64) -> NotVerified {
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
fn the_same_seed_runs_the_same_walks_and_gives_the_same_report() {
    let (first, again) = (walked(7), walked(7));
    assert_eq!(first.message(), again.message());
    assert_eq!(first.report().to_string(), again.report().to_string());
}

#[test]
fn a_walk_finds_a_longer_sequence_and_it_is_shrunk() {
    let not = walked(7);
    let holds = ".holds_as_provided(\"TheCountsAddUp\", /* the check */)";
    let story = completed_twice("2026-01-01T00:00:00.000Z", holds);
    assert_snapshot!("a_walk_finds_a_longer_sequence_and_it_is_shrunk", not.message());
    let breach = (not.report().rules()[0].breach()).expect("broken");
    assert_eq!((breach.commands(), breach.found()), (3, Found::Walk { walk: 1, commands: 8 }));
    // As short as the shortest: no sequence of two commands breaks it, and
    // the one of three the search finds is this one.
    assert_eq!(breach.story().expect("a driver's breach is a story").to_string(), story);
}
