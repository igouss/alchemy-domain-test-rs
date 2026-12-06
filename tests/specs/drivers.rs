//! A driver declared from typed handlers, sync or async; what it does with
//! what it has no handler for; and the problems of its declaration. The
//! system with no events is the todo service (`examples/todo`).

use super::{add, at};
use alchemy_domain_test::driver::{
    CommandRef, Driver, DriverError, DriverFuture, DriverProblem, HandlerDriver, QueryRef,
};
use alchemy_domain_test::dynamic::{DynSpec, Name, Val};
use alchemy_domain_test::host::block_on;
use alchemy_domain_test::model::Services;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::{Page, PageOptions, Take};
use std::future::ready;
use std::time::Duration;
use todo_service::{
    AddRejection, AddTodo, CompleteTodo, NoSuchTodo, TAKE, Todo, TodoApp, TodoById, TodoTable,
    Todos, add_todo, complete_todo, todo_by_id, todo_service, todos,
};

fn todo(id: &str, title: &str, done: bool, added: &str) -> Todo {
    Todo {
        id: id.into(),
        title: title.into(),
        done,
        added: at(added),
    }
}

/// The todo service, each handler awaiting I/O first, as one over a
/// database would; its sessions made by an async start.
fn async_todo_service() -> HandlerDriver<TodoApp<TodoTable>> {
    DriverBuilder::new_async(async || {
        ready(()).await;
        Ok(TodoApp::default())
    })
    .command_async::<AddTodo>(async |app, add, _| {
        ready(()).await;
        add_todo(app, add)
    })
    .command_async::<CompleteTodo>(async |app, complete, _| {
        ready(()).await;
        complete_todo(app, &complete)
    })
    .query_async::<TodoById>(async |app, id, _| {
        ready(()).await;
        todo_by_id(app, &id)
    })
    .paged_query_async::<Todos>(TAKE, async |app, (), page, _| {
        ready(()).await;
        todos(app, page)
    })
    .clock_async(async |app, at| {
        ready(()).await;
        app.set_clock(at)
    })
    .advance_async(async |app, by: Duration| {
        ready(()).await;
        app.now = app.now + by;
        Ok(())
    })
    .build()
    .expect("one handler each")
}

/// What any todo list does, whatever keeps its todos.
fn a_todo_is_added_completed_and_listed() -> Spec {
    Spec::new()
        .clock(at("2026-03-01T09:00:00Z"))
        .when(add("t-1", "milk"))
        .replied(todo("t-1", "milk", false, "2026-03-01T09:00:00Z"))
        .advance(Duration::from_secs(3600))
        .setup(add("t-2", "eggs"))
        .setup(add("t-3", "bread"))
        .when(add("t-1", "again"))
        .rejected(AddRejection::AlreadyAdded)
        .when(CompleteTodo { id: "t-1".into() })
        .replied(todo("t-1", "milk", true, "2026-03-01T09:00:00Z"))
        .query::<TodoById>(
            "t-2".into(),
            todo("t-2", "eggs", false, "2026-03-01T10:00:00Z"),
        )
        .query_rejected::<TodoById>("t-9".into())
        .rejected(NoSuchTodo { id: "t-9".into() })
        // Two a page by default, at most three.
        .query_page::<Todos>(
            (),
            PageOptions::new(),
            Page {
                entries: vec![
                    todo("t-1", "milk", true, "2026-03-01T09:00:00Z"),
                    todo("t-2", "eggs", false, "2026-03-01T10:00:00Z"),
                ],
                cursor: Some("t-2".into()),
            },
        )
        .query_page_is::<Todos>((), PageOptions::new().take(10), |page| {
            (page.entries.len() == 3 && page.cursor.is_none())
                .then_some(())
                .ok_or_else(|| format!("{} todos", page.entries.len()))
        })
        .query_is::<TodoById>("t-3".into(), |todo| {
            (!todo.done).then_some(()).ok_or_else(|| "done".to_string())
        })
}

#[test]
fn typed_handlers_drive_a_system_with_no_events() {
    a_todo_is_added_completed_and_listed().check_on(&todo_service());
}

#[test]
fn async_handlers_drive_the_same_system_the_same_way() {
    a_todo_is_added_completed_and_listed().check_on(&async_todo_service());
    // Run on any executor, as a driver doing real I/O is.
    block_on(a_todo_is_added_completed_and_listed().run_on(&async_todo_service()))
        .expect("the spec holds");
}

#[test]
fn each_run_starts_a_fresh_session() {
    let spec =
        Spec::new()
            .when(add("t-1", "milk"))
            .replied(todo("t-1", "milk", false, "2026-01-01"));
    let app = todo_service();
    spec.check_on(&app);
    // Run again, the todo is not there yet: it is not rejected as added.
    spec.check_on(&app);
}

#[test]
fn a_command_or_a_query_with_no_handler_dies_naming_it() {
    let app = DriverBuilder::new(TodoApp::<TodoTable>::default)
        .build()
        .expect("nothing to clash");
    let failed = Spec::new()
        .when(add("t-1", "milk"))
        .outcome_on(&app)
        .expect_err("no handler");
    assert_eq!(
        failed.reason(),
        "When: AddTodo died: the driver has no handler for the command AddTodo"
    );
    let failed = Spec::new()
        .query::<TodoById>("t-1".into(), todo("t-1", "milk", false, "2026-01-01"))
        .outcome_on(&app)
        .expect_err("no handler");
    assert_eq!(
        failed.reason(),
        "Query: TodoById died: the driver has no handler for the query TodoById"
    );
}

#[test]
fn a_value_of_another_type_dies() {
    let app = todo_service();
    let services = Services::default();
    let mut session = block_on(app.start()).expect("a session");
    let sent = block_on(app.send(
        &mut session,
        &CommandRef::of::<AddTodo>(),
        &Val::new(5_i64),
        &services,
    ));
    assert_eq!(sent, Exit::Die(Defect::new("AddTodo was sent a i64")));
    let asked = block_on(app.query(
        &mut session,
        &QueryRef::of::<TodoById>(),
        &Val::new(5_i64),
        &PageOptions::new(),
        &services,
    ));
    assert_eq!(
        asked,
        Exit::Die(Defect::new("TodoById was asked with another input type"))
    );
}

#[test]
fn handling_a_command_or_a_query_twice_is_a_problem_of_the_declaration() {
    let Err(error) = DriverBuilder::new(TodoApp::<TodoTable>::default)
        .command::<AddTodo>(|_, _, _| Exit::Failure(AddRejection::EmptyTitle))
        .command_async::<AddTodo>(async |_, _, _| Exit::Failure(AddRejection::EmptyTitle))
        .query::<TodoById>(|_, id, _| Exit::Failure(NoSuchTodo { id }))
        .query::<TodoById>(|_, id, _| Exit::Failure(NoSuchTodo { id }))
        .paged_query::<Todos>(Take::DEFAULT, |_, (), _, _| {
            Exit::Success(Page {
                entries: Vec::<Todo>::new(),
                cursor: None,
            })
        })
        .clock(|_, _| Ok(()))
        .clock(|_, _| Ok(()))
        .advance(|_, _| Ok(()))
        .advance_async(async |_, _| Ok(()))
        .build()
    else {
        panic!("the driver is refused");
    };
    assert_eq!(
        error,
        DriverError {
            problems: vec![
                DriverProblem::TwoCommandHandlers {
                    command: Name::from("AddTodo")
                },
                DriverProblem::TwoQueryHandlers {
                    query: Name::from("TodoById")
                },
                DriverProblem::TwoClocks,
                DriverProblem::TwoAdvances,
            ]
        }
    );
    assert_eq!(
        error.to_string(),
        [
            "the driver is not well defined:",
            "  - two handlers handle the command AddTodo",
            "  - two handlers answer the query TodoById",
            "  - two handlers set the clock",
            "  - two handlers move the clock forward",
        ]
        .join("\n")
    );
}

#[test]
fn a_driver_with_no_clock_fails_a_clock_step() {
    let app = DriverBuilder::new(TodoApp::<TodoTable>::default)
        .build()
        .expect("nothing to clash");
    let failed = Spec::new()
        .clock(at("2026-03-01"))
        .outcome_on(&app)
        .expect_err("no clock");
    assert_eq!(
        failed.reason(),
        "Clock: the driver has no handler that sets the clock"
    );
    let failed = Spec::new()
        .advance(Duration::from_secs(60))
        .outcome_on(&app)
        .expect_err("no clock");
    assert_eq!(
        failed.reason(),
        "Advance: the driver has no handler that moves the clock forward"
    );
}

#[test]
fn a_session_that_cannot_start_fails_before_any_step() {
    let app = DriverBuilder::new_async(async || -> Result<TodoApp<TodoTable>, Defect> {
        Err(Defect::new("the database is down"))
    })
    .build()
    .expect("nothing to clash");
    let failed = Spec::new()
        .when(add("t-1", "milk"))
        .outcome_on(&app)
        .expect_err("no session");
    assert_eq!(
        failed.reason(),
        "the driver could not start a session: the database is down"
    );
    assert_eq!((failed.step(), failed.steps().len()), (0, 0));
}

/// A system that names what it is sent by name: it answers each command
/// with the command itself, and holds no clock. Written against the
/// erased trait, as a driver of a system defined at run time is.
struct Echo;

impl Driver for Echo {
    type Session = Vec<Val>;

    fn start(&self) -> DriverFuture<'_, Result<Vec<Val>, Defect>> {
        Box::pin(ready(Ok(Vec::new())))
    }

    fn send<'a>(
        &'a self,
        sent: &'a mut Vec<Val>,
        command: &'a CommandRef,
        value: &'a Val,
        _: &'a Services,
    ) -> DriverFuture<'a, Exit<Val, Val>> {
        sent.push(value.clone());
        Box::pin(ready(match command.name().as_str() {
            "Ping" => Exit::Success(value.clone()),
            other => Exit::Failure(Val::new(format!("no {other}"))),
        }))
    }

    fn query<'a>(
        &'a self,
        sent: &'a mut Vec<Val>,
        query: &'a QueryRef,
        _: &'a Val,
        _: &'a PageOptions,
        _: &'a Services,
    ) -> DriverFuture<'a, Exit<Val, Val>> {
        Box::pin(ready(match query.name().as_str() {
            "Sent" => Exit::Success(Val::new(sent.len())),
            other => Exit::Die(Defect::new(format!("no query {other}"))),
        }))
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
struct Ping;

#[derive(Clone, Debug, PartialEq, Message)]
struct Pong;

#[test]
fn a_dynamic_spec_names_what_it_sends_and_asks() {
    use alchemy_domain_test::dynamic::Check;
    DynSpec::new()
        .when(Val::new(Ping))
        .replied(Val::new(Ping))
        .when(Val::new(Pong))
        .rejected(Val::new("no Pong".to_string()))
        .query(
            "Sent",
            Val::unit(),
            PageOptions::new(),
            Check::equals(Val::new(2_usize)),
        )
        .check_on(&Echo);
}

#[test]
fn a_hand_written_driver_controls_no_clock_unless_it_says() {
    let failed = Spec::new()
        .clock(at("2026-03-01"))
        .outcome_on(&Echo)
        .expect_err("no clock");
    assert_eq!(
        failed.reason(),
        "Clock: the driver does not control its clock: it cannot set it"
    );
    let failed = Spec::new()
        .advance(Duration::from_secs(1))
        .outcome_on(&Echo)
        .expect_err("no clock");
    assert_eq!(
        failed.reason(),
        "Advance: the driver does not control its clock: it cannot move it"
    );
}

/// What a counter defined at run time, by specs alone, is sent: by its tag.
#[derive(Clone, Debug, PartialEq, Message)]
struct Add {
    n: i64,
}

#[test]
fn a_dynamic_spec_runs_on_a_host_of_a_model_defined_at_run_time() {
    use alchemy_domain_test::dynamic::{AggregateSpec, CommandSpec, Fault, ModelSpec};
    let added = |value: &Val| {
        value
            .downcast_ref::<Add>()
            .map(|add| add.n)
            .ok_or_else(|| Fault::new("not an Add"))
    };
    let counter = AggregateSpec::new(
        "Counter",
        Val::new(0_i64),
        move |state: &mut Val, event: &Val, _: &_| {
            let total = state
                .downcast_ref::<i64>()
                .copied()
                .ok_or_else(|| Fault::new("a total"))?;
            *state = Val::new(total + added(event)?);
            Ok(())
        },
    )
    .command(CommandSpec::new(
        "Add",
        |_: &Val| Ok("c-1".to_string()),
        move |_: &Val, command: &Val, _: &_| {
            Ok(if added(command)? > 0 {
                Ok(vec![command.clone()])
            } else {
                Err(Val::new("not positive".to_string()))
            })
        },
        |state: &Val, _: &[Val], _: &Val| Ok(state.clone()),
    ));
    let model = ModelSpec::new("Counters")
        .aggregate(counter)
        .build()
        .expect("a model of specs builds");
    DynSpec::new()
        .setup(Val::new(Add { n: 2 }))
        .when(Val::new(Add { n: 3 }))
        .replied(Val::new(5_i64))
        .when(Val::new(Add { n: 0 }))
        .rejected(Val::new("not positive".to_string()))
        .check_on(&HostDriver::new(model));
}
