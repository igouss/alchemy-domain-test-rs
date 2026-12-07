//! The todo service against the event-sourced todo list: every command
//! sent to both, every clock move made on both, and the probe queries
//! asked of both, their answers held to be the same.

use super::todo_model::todo_model;
use super::{at, completed_twice, indented};
use alchemy_domain_test::driver::AppDriver;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::PageOptions;
use alchemy_domain_test::verify::{Action, Answered, Found};
use todo_service::*;

/// The commands, the todo added on the first of February.
#[story]
fn actions() -> [Action; 3] {
    [
        act(AddTodo { id: "t-1", title: "milk" }).at(at("2026-02-01T00:00:00Z")),
        act(CompleteTodo { id: "t-1" }),
        act(RemoveTodo { id: "t-1" }),
    ]
}

#[test]
#[story]
fn the_shortest_divergence_from_the_model_is_a_story_of_what_the_model_answers() {
    let model = InMemory::new(todo_model());
    let not = Verify::driver(&AppDriver::<TodoApp>::new(Storage::CountedTable))
        .commands(actions())
        .depth(3)
        .walks(0, 0)
        .conforms_to(&model)
        .probe(TodoCounts, ())
        .run()
        .expect_err("the store miscounts a second completion");
    let story = completed_twice(
        "2026-02-01T00:00:00.000Z",
        ".query(TodoCounts, (), Counts { open: 0, done: 1 })",
    );
    assert_eq!(
        not.message,
        [
            "the system answers as its reference does is broken: they answer TodoCounts(()) differently",
            "    the system    answered Counts { open: -1, done: 2 }",
            "    the reference answered Counts { open: 0, done: 1 }",
            "  The shortest sequence found that breaks it (3 commands: every shorter sequence was run), as a story, asserting what the reference answers:",
            &indented(&story),
            "",
            "  ✓ the system never dies: checked, looked at 293 times",
            "  ✗ the system answers as its reference does: broken, looked at 268 times",
            "  ✓ the reference never dies: checked, looked at 293 times",
            "  39 sequences run: every sequence of up to 3 commands, and no walks",
        ]
        .join("\n")
    );
    let breach = (not.report.properties[1].breach.as_ref()).expect("a divergence");
    assert_eq!((breach.commands, breach.found), (3, Found::Searched));
    assert_eq!(
        breach.answered,
        Some(Answered {
            asked: "TodoCounts(())",
            system: "answered Counts { open: -1, done: 2 }",
            reference: "answered Counts { open: 0, done: 1 }",
        })
    );

    // The story holds of the model, and of the service that counts when
    // asked; the store that miscounts fails it where it diverged.
    breach.story.check_on(&model);
    breach.story.check_on(&AppDriver::<TodoApp>::new(Storage::Table));
    let failed = (breach.story)
        .outcome_on(&AppDriver::<TodoApp>::new(Storage::CountedTable))
        .expect_err("it miscounts");
    assert_eq!(failed.step(), 8);
    assert_eq!(
        failed.reason(),
        "Query: TodoCounts(())\n  expected Counts { open: 0, done: 1 }\n  actual   Counts { open: -1, done: 2 }"
    );

    // Every line of the story printed, pasted: it reads as the same story,
    // holds of the model, and fails the store that miscounts the same way.
    let pasted = Story::new()
        .clock("2026-02-01T00:00:00.000Z")
        .when(AddTodo { id: "t-1", title: "milk" })
        .replied(Todo { id: "t-1", title: "milk", done: false, added: "2026-02-01T00:00:00.000Z" })
        .when(CompleteTodo { id: "t-1" })
        .replied(Todo { id: "t-1", title: "milk", done: true, added: "2026-02-01T00:00:00.000Z" })
        .when(CompleteTodo { id: "t-1" })
        .replied(Todo { id: "t-1", title: "milk", done: true, added: "2026-02-01T00:00:00.000Z" })
        .query(TodoCounts, (), Counts { open: 0, done: 1 });
    assert_eq!(pasted.to_string(), story);
    pasted.check_on(&model);
    let again = (pasted.outcome_on(&AppDriver::<TodoApp>::new(Storage::CountedTable)))
        .expect_err("it miscounts");
    assert_eq!(again.to_string(), failed.to_string());
}

#[test]
#[story]
fn the_service_conforms_to_the_model() {
    let model = InMemory::new(todo_model());
    let report = Verify::driver(&AppDriver::<TodoApp>::new(Storage::Table))
        .commands(actions())
        .commands([
            act(AddTodo { id: "t-2", title: "eggs" }),
            act(AddTodo { id: "t-3", title: "" }),
        ])
        .depth(3)
        .walks(20, 8)
        .conforms_to(&model)
        .probe(TodoCounts, ())
        .probe(TodoById, "t-1")
        .probe_page(Todos, (), PageOptions::new().take(3))
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    assert_eq!(
        report.to_string(),
        [
            "  ✓ the system never dies: checked, looked at 3237 times",
            "  ✓ the system answers as its reference does: checked, looked at 3149 times",
            "  ✓ the reference never dies: checked, looked at 3237 times",
            "  175 sequences run: every sequence of up to 3 commands, and 20 walks of 8 commands (seed 1)",
        ]
        .join("\n")
    );
}
