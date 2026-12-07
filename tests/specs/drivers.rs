//! An application driven through its own ports ([`App`]): its commands
//! and queries, sync or async; the configuration its driver starts it from;
//! what it does with what it does not list; a clock it does not control; a
//! session that cannot start. The system with no events is the todo
//! service (`examples/todo`).

use super::at;
use alchemy_domain_test::driver::{App, AppDriver, Asks, Driver, DriverFuture, Sends};
use alchemy_domain_test::dynamic::{DynStory, Key, Val};
use alchemy_domain_test::host::block_on;
use alchemy_domain_test::model::Services;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::{Page, PageOptions};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::future::ready;
use std::rc::Rc;
use std::time::Duration;
use todo_service::{
    AddRejection, AddTodo, CompleteTodo, NoSuchTodo, START, Storage, Todo, TodoApp, TodoById, Todos,
};

fn todo(id: &str, title: &str, done: bool, added: &str) -> Todo {
    Todo { id: id.into(), title: title.into(), done, added: at(added) }
}

/// The todo service, each of its operations awaiting I/O first, as one over
/// a database would, then doing what the service does.
struct AwaitingTodos(TodoApp);

impl App for AwaitingTodos {
    type Config = Storage;
    type Commands = (AddTodo, CompleteTodo);
    type Queries = (TodoById, Todos);

    async fn start(storage: &Storage) -> Result<AwaitingTodos, Defect> {
        ready(()).await;
        Ok(AwaitingTodos(TodoApp::start(storage).await?))
    }

    async fn set_clock(&mut self, at: Timestamp) -> Result<(), Defect> {
        ready(()).await;
        self.0.set_clock(at).await
    }

    async fn advance(&mut self, by: Duration) -> Result<(), Defect> {
        ready(()).await;
        self.0.advance(by).await
    }
}

impl Sends<AddTodo> for AwaitingTodos {
    async fn send(&mut self, add: AddTodo, services: &Services) -> Exit<Todo, AddRejection> {
        ready(()).await;
        self.0.send(add, services).await
    }
}

impl Sends<CompleteTodo> for AwaitingTodos {
    async fn send(
        &mut self,
        complete: CompleteTodo,
        services: &Services,
    ) -> Exit<Todo, NoSuchTodo> {
        ready(()).await;
        self.0.send(complete, services).await
    }
}

impl Asks<TodoById> for AwaitingTodos {
    async fn ask(
        &mut self,
        id: String,
        page: &PageOptions,
        services: &Services,
    ) -> Exit<Todo, NoSuchTodo> {
        ready(()).await;
        Asks::<TodoById>::ask(&mut self.0, id, page, services).await
    }
}

impl Asks<Todos> for AwaitingTodos {
    async fn ask(
        &mut self,
        (): (),
        page: &PageOptions,
        services: &Services,
    ) -> Exit<Page<Todo>, Never> {
        ready(()).await;
        Asks::<Todos>::ask(&mut self.0, (), page, services).await
    }
}

/// An app that lists nothing, and does not control its clock.
struct Bare;

impl App for Bare {
    type Config = ();
    type Commands = ();
    type Queries = ();

    fn start((): &()) -> impl Future<Output = Result<Bare, Defect>> {
        ready(Ok(Bare))
    }
}

/// An app whose store cannot be reached.
struct Down;

impl App for Down {
    type Config = ();
    type Commands = ();
    type Queries = ();

    fn start((): &()) -> impl Future<Output = Result<Down, Defect>> {
        ready(Err(Defect::new("the database is down")))
    }
}

/// A database server: each schema on it a table of todos' titles, by id.
#[derive(Default)]
struct Server {
    schemas: RefCell<Vec<BTreeMap<String, String>>>,
}

/// A todo list kept in a schema of its own on the server its driver is
/// configured with.
struct Hosted {
    server: Rc<Server>,
    schema: usize,
}

impl App for Hosted {
    type Config = Rc<Server>;
    type Commands = (AddTodo,);
    type Queries = (TodoById,);

    /// A new schema on the server, for this run alone.
    fn start(server: &Rc<Server>) -> impl Future<Output = Result<Hosted, Defect>> {
        let mut schemas = server.schemas.borrow_mut();
        schemas.push(BTreeMap::new());
        ready(Ok(Hosted { server: server.clone(), schema: schemas.len() - 1 }))
    }
}

impl Hosted {
    fn todo(id: String, title: String) -> Todo {
        Todo { id, title, done: false, added: START }
    }
}

impl Sends<AddTodo> for Hosted {
    fn send(
        &mut self,
        add: AddTodo,
        _: &Services,
    ) -> impl Future<Output = Exit<Todo, AddRejection>> {
        let mut schemas = self.server.schemas.borrow_mut();
        let titles = &mut schemas[self.schema];
        ready(if titles.contains_key(&add.id) {
            Exit::Failure(AddRejection::AlreadyAdded)
        } else {
            titles.insert(add.id.clone(), add.title.clone());
            Exit::Success(Hosted::todo(add.id, add.title))
        })
    }
}

impl Asks<TodoById> for Hosted {
    fn ask(
        &mut self,
        id: String,
        _: &PageOptions,
        _: &Services,
    ) -> impl Future<Output = Exit<Todo, NoSuchTodo>> {
        let title = self.server.schemas.borrow()[self.schema].get(&id).cloned();
        ready(match title {
            Some(title) => Exit::Success(Hosted::todo(id, title)),
            None => Exit::Failure(NoSuchTodo { id }),
        })
    }
}

#[test]
#[story]
fn an_app_starts_each_run_from_the_configuration_its_driver_holds() {
    let server = Rc::new(Server::default());
    let app = AppDriver::<Hosted>::new(server.clone());
    let story = Story::new()
        .when(todo_service::AddTodo { id: "t-1", title: "milk" })
        .replied(todo("t-1", "milk", false, "2026-01-01"))
        .query(TodoById, "t-1", todo("t-1", "milk", false, "2026-01-01"));
    story.check_on(&app);
    // Run again, on a schema of its own: the todo is not there yet.
    story.check_on(&app);
    let schemas = server.schemas.borrow();
    let milk = BTreeMap::from([("t-1".to_string(), "milk".to_string())]);
    assert_eq!(*schemas, [milk.clone(), milk]);
}

/// What any todo list does, whatever keeps its todos.
#[story]
fn a_todo_is_added_completed_and_listed() -> Story {
    Story::new()
        .clock("2026-03-01T09:00:00Z")
        .when(todo_service::AddTodo { id: "t-1", title: "milk" })
        .replied(todo("t-1", "milk", false, "2026-03-01T09:00:00Z"))
        .advance(Duration::from_secs(3600))
        .when(todo_service::AddTodo { id: "t-2", title: "eggs" })
        .when(todo_service::AddTodo { id: "t-3", title: "bread" })
        .when(todo_service::AddTodo { id: "t-1", title: "again" })
        .rejected(AddRejection::AlreadyAdded)
        .when(CompleteTodo { id: "t-1" })
        .replied(todo("t-1", "milk", true, "2026-03-01T09:00:00Z"))
        .query(TodoById, "t-2", todo("t-2", "eggs", false, "2026-03-01T10:00:00Z"))
        .query_rejected(TodoById, "t-9")
        .rejected(NoSuchTodo { id: "t-9" })
        // Two a page by default, at most three.
        .query_page(
            Todos,
            (),
            PageOptions::new(),
            Page {
                entries: vec![
                    todo("t-1", "milk", true, "2026-03-01T09:00:00Z"),
                    todo("t-2", "eggs", false, "2026-03-01T10:00:00Z"),
                ],
                cursor: Some("t-2"),
            },
        )
        .query_page_is(Todos, (), PageOptions::new().take(10), |page| {
            (page.entries.len() == 3 && page.cursor.is_none())
                .then_some(())
                .ok_or_else(|| format!("{} todos", page.entries.len()))
        })
        .query_is(TodoById, "t-3", |todo| {
            (!todo.done).then_some(()).ok_or_else(|| "done".to_string())
        })
}

#[test]
fn an_app_drives_a_system_with_no_events() {
    a_todo_is_added_completed_and_listed().check_on(&AppDriver::<TodoApp>::new(Storage::Table));
}

#[test]
fn an_app_that_awaits_drives_the_same_system_the_same_way() {
    let app = AppDriver::<AwaitingTodos>::new(Storage::Table);
    a_todo_is_added_completed_and_listed().check_on(&app);
    // Run on any executor, as a driver doing real I/O is.
    block_on(a_todo_is_added_completed_and_listed().run_on(&app)).expect("the story holds");
}

#[test]
#[story]
fn each_run_starts_a_fresh_session() {
    let story = Story::new()
        .when(todo_service::AddTodo { id: "t-1", title: "milk" })
        .replied(todo("t-1", "milk", false, "2026-01-01"));
    let app = AppDriver::<TodoApp>::new(Storage::Table);
    story.check_on(&app);
    // Run again, the todo is not there yet: it is not rejected as added.
    story.check_on(&app);
}

#[test]
#[story]
fn a_command_or_a_query_the_app_does_not_list_dies_naming_it() {
    let app = AppDriver::<Bare>::default();
    let failed = Story::new()
        .when(todo_service::AddTodo { id: "t-1", title: "milk" })
        .outcome_on(&app)
        .expect_err("not listed");
    assert_eq!(
        failed.reason(),
        "When: AddTodo died: the app does not list the command AddTodo in its Commands"
    );
    let failed = Story::new()
        .query(TodoById, "t-1", todo("t-1", "milk", false, "2026-01-01"))
        .outcome_on(&app)
        .expect_err("not listed");
    assert_eq!(
        failed.reason(),
        "Query: TodoById died: the app does not list the query TodoById in its Queries"
    );
}

#[test]
fn a_value_of_another_type_dies() {
    let app = AppDriver::<TodoApp>::new(Storage::Table);
    let services = Services::default();
    let mut session = block_on(app.start()).expect("a session");
    let sent =
        block_on(app.send(&mut session, &Key::command::<AddTodo>(), &Val::new(5_i64), &services));
    assert_eq!(sent, Exit::Die(Defect::new("AddTodo was sent a i64")));
    let asked = block_on(app.query(
        &mut session,
        &Key::query::<TodoById>(),
        &Val::new(5_i64),
        &PageOptions::new(),
        &services,
    ));
    assert_eq!(asked, Exit::Die(Defect::new("TodoById was asked with another input type")));
}

#[test]
#[story]
fn an_app_that_does_not_control_its_clock_fails_a_clock_step() {
    let app = AppDriver::<Bare>::default();
    let failed = Story::new().clock("2026-03-01").outcome_on(&app).expect_err("no clock");
    assert_eq!(failed.reason(), "Clock: the driver does not control its clock: it cannot set it");
    let failed =
        Story::new().advance(Duration::from_secs(60)).outcome_on(&app).expect_err("no clock");
    assert_eq!(
        failed.reason(),
        "Advance: the driver does not control its clock: it cannot move it"
    );
}

#[test]
#[story]
fn a_session_that_cannot_start_fails_before_any_step() {
    let app = AppDriver::<Down>::default();
    let failed = Story::new()
        .when(todo_service::AddTodo { id: "t-1", title: "milk" })
        .outcome_on(&app)
        .expect_err("no session");
    assert_eq!(failed.reason(), "the driver could not start a session: the database is down");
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
        command: &'a Key,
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
        query: &'a Key,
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
fn a_dynamic_story_names_what_it_sends_and_asks() {
    use alchemy_domain_test::dynamic::Check;
    DynStory::black_box()
        .when(Val::new(Ping))
        .replied(Val::new(Ping))
        .when(Val::new(Pong))
        .rejected(Val::new("no Pong".to_string()))
        .query("Sent", Val::unit(), PageOptions::new(), Check::equals(Val::new(2_usize)))
        .check_on(&Echo);
}

#[test]
#[story]
fn a_hand_written_driver_controls_no_clock_unless_it_says() {
    let failed = Story::new().clock("2026-03-01").outcome_on(&Echo).expect_err("no clock");
    assert_eq!(failed.reason(), "Clock: the driver does not control its clock: it cannot set it");
    let failed =
        Story::new().advance(Duration::from_secs(1)).outcome_on(&Echo).expect_err("no clock");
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
fn a_dynamic_story_runs_on_a_model_defined_at_run_time_in_memory() {
    use alchemy_domain_test::dynamic::{AggregateSpec, CommandSpec, Fault, ModelSpec};
    let added = |value: &Val| {
        value.downcast_ref::<Add>().map(|add| add.n).ok_or_else(|| Fault::new("not an Add"))
    };
    let counter = AggregateSpec::new(
        "Counter",
        Val::new(0_i64),
        move |state: &mut Val, event: &Val, _: &_| {
            let total =
                state.downcast_ref::<i64>().copied().ok_or_else(|| Fault::new("a total"))?;
            *state = Val::new(total + added(event)?);
            Ok(())
        },
    )
    .command(CommandSpec::new(
        "Add",
        |_: &Val| Ok("c-1".to_string()),
        move |_: &Val, command: &Val, _: &_| {
            Ok(if added(command)? > 0 {
                Exit::Success(vec![command.clone()])
            } else {
                Exit::Failure(Val::new("not positive".to_string()))
            })
        },
        |state: &Val, _: &[Val], _: &Val| Ok(state.clone()),
    ));
    let model =
        ModelSpec::new("Counters").aggregate(counter).build().expect("a model of specs builds");
    DynStory::black_box()
        .when(Val::new(Add { n: 2 }))
        .when(Val::new(Add { n: 3 }))
        .replied(Val::new(5_i64))
        .when(Val::new(Add { n: 0 }))
        .rejected(Val::new("not positive".to_string()))
        .check_on(&InMemory::new(model));
}
