Up: [README.md](../README.md)

## Systems that are not event-sourced

Beyond upstream, a system that is not event-sourced (a CRUD
service over SQL, a hexagonal app's ports, an HTTP API) is specified and verified through what its clients do
and observe: its commands, their replies and rejections, and its queries. It declares them with this crate's
`Command` and `Query` traits, and is driven through its own ports as an `App` (module `driver`). The todo
service (`examples/todo`, the `todo-service` crate) keeps its todos in a table, the one its configuration
chooses as it starts, and has no aggregate, event or projection:

```rust
# use alchemy_domain_test::driver::AppDriver;
# use alchemy_domain_test::prelude::*;
# use todo_service::{AddRejection, AddTodo, Todo};
# mod shown {
#     use alchemy_domain_test::driver::{App, Asks, Sends};
#     use alchemy_domain_test::model::Services;
#     use alchemy_domain_test::prelude::*;
#     use alchemy_domain_test::query::{Page, PageOptions};
#     use std::future::ready;
#     use std::time::Duration;
#     use todo_service::*;
#     #[derive(Debug)]
#     pub struct TodoApp { store: Box<dyn TodoStore>, now: Timestamp }
pub enum Storage { Table, CountedTable }               // which store it opens, chosen as it starts
#     impl Storage {
#         fn open(&self) -> Box<dyn TodoStore> {
#             match self {
#                 Storage::Table => Box::new(TodoTable::default()),
#                 Storage::CountedTable => Box::new(CountedTodoTable::default()),
#             }
#         }
#     }

impl App for TodoApp {
    type Config = Storage;                                // what its driver starts each run's app from
    type Commands = (AddTodo, CompleteTodo, RemoveTodo);  // each with its Sends impl
    type Queries = (TodoById, Todos, TodoCounts);         // each with its Asks impl

    fn start(storage: &Storage) -> impl Future<Output = Result<TodoApp, Defect>> {  // each run of a story a fresh app
        ready(Ok(TodoApp { store: storage.open(), now: START }))  // an empty store of the kind it says
    }

    fn set_clock(&mut self, at: Timestamp) -> impl Future<Output = Result<(), Defect>> {  // a clock step, Action::at
        ready(if at < self.now {
            Err(Defect::new(format!("the clock only moves forward, not from {} to {at}", self.now)))
        } else {
            self.now = at;
            Ok(())
        })
    }
    fn advance(&mut self, by: Duration) -> impl Future<Output = Result<(), Defect>> {
        self.now = self.now + by;
        ready(Ok(()))
    }
}

impl Sends<AddTodo> for TodoApp {
    fn send(&mut self, add: AddTodo, _: &Services) -> impl Future<Output = Exit<Todo, AddRejection>> {
        ready(if add.title.is_empty() {
            Exit::Failure(AddRejection::EmptyTitle)
        } else if self.store.get(&add.id).is_some() {
            Exit::Failure(AddRejection::AlreadyAdded)
        } else {
            let todo = Todo { id: add.id, title: add.title, done: false, added: self.now };
            self.store.put(todo.clone());
            Exit::Success(todo)
        })
    }
}

impl Asks<Todos> for TodoApp {
    fn ask(&mut self, (): (), page: &PageOptions, _: &Services) -> impl Future<Output = Exit<Page<Todo>, Never>> {
        let take = usize::try_from(TAKE.clamp(page.take)).unwrap_or(usize::MAX);   // two a page, three at most
        let (entries, more) = self.store.after(page.after.as_deref(), take);
        let cursor = more.then(|| entries.last().map(|todo| todo.id.clone())).flatten();   // the last id while more follow
        ready(Exit::Success(Page { entries, cursor }))
    }
}
#     impl Sends<CompleteTodo> for TodoApp {
#         fn send(&mut self, complete: CompleteTodo, _: &Services) -> impl Future<Output = Exit<Todo, NoSuchTodo>> {
#             ready(match self.store.get(&complete.id) {
#                 Some(mut todo) => {
#                     todo.done = true;
#                     self.store.put(todo.clone());
#                     Exit::Success(todo)
#                 }
#                 None => Exit::Failure(NoSuchTodo { id: complete.id }),
#             })
#         }
#     }
#     impl Sends<RemoveTodo> for TodoApp {
#         fn send(&mut self, remove: RemoveTodo, _: &Services) -> impl Future<Output = Exit<(), NoSuchTodo>> {
#             ready(match self.store.delete(&remove.id) {
#                 Some(_) => Exit::Success(()),
#                 None => Exit::Failure(NoSuchTodo { id: remove.id }),
#             })
#         }
#     }
#     impl Asks<TodoById> for TodoApp {
#         fn ask(&mut self, id: String, _: &PageOptions, _: &Services) -> impl Future<Output = Exit<Todo, NoSuchTodo>> {
#             ready(self.store.get(&id).map_or(Exit::Failure(NoSuchTodo { id }), Exit::Success))
#         }
#     }
#     impl Asks<TodoCounts> for TodoApp {
#         fn ask(&mut self, (): (), _: &PageOptions, _: &Services) -> impl Future<Output = Exit<Counts, Never>> {
#             ready(Exit::Success(self.store.counts()))
#         }
#     }
# }
# use shown::{Storage, TodoApp};
# #[story]
# fn main() {

let service = AppDriver::<TodoApp>::new(Storage::Table);  // the service as it ships
let counted = AppDriver::<TodoApp>::new(Storage::CountedTable);  // the store that miscounts
# for app in [&service, &counted] {
#     Story::new()
#         .when(AddTodo { id: "t-1", title: "milk" })
#         .replied(Todo { id: "t-1", title: "milk", done: false, added: "2026-01-01T00:00:00Z" })
#         .when(AddTodo { id: "t-2", title: "" })
#         .rejected(AddRejection::EmptyTitle)
#         .check_on(app);
# }
# }
```

- **Apps and drivers.** An `App` lists the commands it takes and the queries it answers, as tuples, each with
  its `Sends<C>` or `Asks<Q>` impl (a command listed without one does not compile); its methods return
  futures: an app with I/O writes `async fn`s, and one with nothing to await (the todo service) returns
  `std::future::ready`. `start` makes a fresh,
  isolated one per run (an empty store, a new schema) from the app's `Config`, which its driver holds
  (`AppDriver::new(config)`: a database's address, a pool, a fixture; `()` for an app that needs none), and
  fails the story before any step when it cannot. <!-- test: tests/stories/specs/drivers.rs::a_session_that_cannot_start_fails_before_any_step --> <!-- test: tests/stories/specs/drivers.rs::each_run_starts_a_fresh_session --> <!-- test: tests/stories/specs/drivers.rs::an_app_starts_each_run_from_the_configuration_its_driver_holds --> An app that does not control its clock leaves
  `set_clock` and `advance` out: a story's `clock` or `advance` step fails on it, saying so. <!-- test: tests/stories/specs/drivers.rs::an_app_that_does_not_control_its_clock_fails_a_clock_step --> `AppDriver<A>`
  runs it as a `Driver`, the erased seam every story and verification runs on: it starts a session per run
  (`start`), sends a command (`send`), asks a query (`query`, for a page when it is paged), each named by a
  `dynamic::Key`, and may set or move the clock; each operation is a future, and ends as an `Exit` (`Die` for
  a defect: a command the app does not list, a broken transport). <!-- test: tests/stories/specs/drivers.rs::a_command_or_a_query_the_app_does_not_list_dies_naming_it --> Any model is a driver as it is:
  `InMemory::new(model)` runs it in memory, so one story holds of both. <!-- test: tests/verification/todo/specs.rs::the_event_sourced_todo_list_holds_the_same_stories -->
- **Stories of what a client sees.** A `Story` of what a client does and sees runs on any driver: `when(c)` with
  `replied(r)` / `rejected(r)` (typed against the last `when`; a rejection no step asserts fails the story),
  `provide(service)`, `clock(at)` / `advance(d)`, the query steps (`query`, `query_is`, `query_rejected`,
  `query_page`, `query_rows`, `query_page_is`, `query_page_rejected`), and `holds(name, check)`: an `async`
  check that reads the system through a `Probe` (`probe.query(Q, input).await?`,
  `probe.query_page(Q, input, page)`) that carries what the story carries, as its steps do, and fails the step with the `Violation` it returns (`?` makes one of a
  query not answered, `.into()` one of a message). A `DynStory`'s check, a driver verification's invariant and a
  story's `holds_as_provided(name, check)` are given a `Probe<'_, AsProvided>`, which asks with what the run provided:
  a query of a context it lacks dies. <!-- test: tests/stories/specs/both.rs::a_dynamic_checks_probe_asks_with_what_the_run_provided --> <!-- test: tests/stories/specs/both.rs::the_crud_bank_holds_every_story --> <!-- test: tests/stories/specs/both.rs::the_event_sourced_bank_holds_the_same_stories --> <!-- test: tests/stories/specs/reports.rs::a_rejection_no_step_asserts --> <!-- test: tests/verification/todo/invariants.rs::the_shortest_sequence_that_breaks_an_invariant_is_a_story --> <!-- test: src/verify/tests/driver.rs::what_is_provided_reaches_every_command_query_and_check_and_starts_each_story --> A step that looks inside the model (`given` history, `then`
  events, states, views, calls, sagas) makes the story one only `InMemory` runs, and `check_on` of an app's
  driver does not compile:

```text
error[E0277]: `AppDriver<TodoApp>` cannot run a story that looks inside the model
```

  A story is a value: write it once in a function and run it on every driver (`check_on(&driver)`,
  `outcome_on`, or `run_on(..).await` on your executor). <!-- test: tests/stories/specs/both.rs::the_crud_bank_holds_every_story --> <!-- test: tests/stories/specs/both.rs::the_event_sourced_bank_holds_the_same_stories --> <!-- test: tests/stories/specs/drivers.rs::an_app_that_awaits_drives_the_same_system_the_same_way --> On a driver it fails step by step, with no events
  section (`tests/verification/todo/specs.rs`: the same stories hold of the service and of an event-sourced todo list); in
  memory, it asserts no committed event and no real external call, which no client sees: <!-- test: tests/stories/specs/reports.rs::a_wrong_reply --> <!-- test: tests/stories/specs/both.rs::in_memory_a_story_of_what_a_client_sees_asserts_no_real_external_call -->

```text
Query: TodoCounts(())
  expected Counts { open: 1, done: 1 }
  actual   Counts { open: 0, done: 2 }

  ✓ 1 When       AddTodo { id: "t-1", title: "milk" }
  ✓ 2 When       AddTodo { id: "t-2", title: "eggs" }
  ✓ 3 When       CompleteTodo { id: "t-1" }
  ✓ 4 Replied    Todo { id: "t-1", title: "milk", done: true, added: 2026-01-01T00:00:00.000Z }
  ✓ 5 When       CompleteTodo { id: "t-1" }
  ✓ 6 Replied    Todo { id: "t-1", title: "milk", done: true, added: 2026-01-01T00:00:00.000Z }
  ✗ 7 Query      TodoCounts(()): expected Counts { open: 1, done: 1 }
                                 got      Counts { open: 0, done: 2 }
    8 Holds      TheCountsAddUp
```

  `DynStory` (module `dynamic`) is its erased face, naming commands and queries by name, for a system defined at
  run time (`DynStory::black_box()` asserts what a client sees, `DynStory::new()` all a model's story does). <!-- test: tests/stories/specs/drivers.rs::a_dynamic_story_names_what_it_sends_and_asks --> <!-- test: tests/platform/dynamic/stories.rs::a_black_box_story_asserts_what_a_client_sees_and_a_whole_one_every_committed_event -->
  Either writes itself back as its steps (`Display`), each value in its `Debug` form. <!-- test: tests/stories/specs/reports.rs::a_story_writes_itself_back_as_its_steps -->

Verifying a driver, and holding a service to a model as its reference, is in [Verifying a driver](verifying-a-driver.md).
