Up: [README.md](../README.md)

## Systems that are not event-sourced

Beyond upstream, a system that is not event-sourced (a CRUD service over SQL, a hexagonal app's ports, an HTTP
API) is specified and verified through what its clients do and observe: its commands, their replies and
rejections, and its queries. It declares them with this crate's `Command` and `Query` traits, and is driven
through its own ports as an `App` (module `driver`). The todo service (`examples/todo`) keeps its todos in a
table, and has no aggregate, event or projection:

```rust
# use alchemy_domain_test::driver::AppDriver;
# use alchemy_domain_test::prelude::*;
# use todo_service::{AddRejection, AddTodo, Todo};
# mod shown {
#     use alchemy_domain_test::driver::{App, Asks, Sends};
#     use alchemy_domain_test::model::Services;
#     use alchemy_domain_test::prelude::*;
#     use alchemy_domain_test::query::{Page, PageOptions};
#     use std::convert::Infallible;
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
    fn ask(&mut self, (): (), page: &PageOptions, _: &Services) -> impl Future<Output = Exit<Page<Todo>, Infallible>> {
        let page = page.request(DEFAULT_TAKE, MAX_TAKE);   // two a page, three at most
        let take = usize::try_from(page.take).unwrap_or(usize::MAX);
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
#         fn ask(&mut self, (): (), _: &PageOptions, _: &Services) -> impl Future<Output = Exit<Counts, Infallible>> {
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

`AppDriver<A>` runs an app as a `Driver`, the seam every story and verification runs on; the model in memory,
`InMemory::new(model)`, is one too, so one story holds of both. `start` makes a fresh, isolated app for each run
(an empty store, a new schema) from the `Config` its driver holds, since a story runs once per order that can
matter and a verification runs many sequences. <!-- test: tests/stories/specs/drivers.rs::each_run_starts_a_fresh_session --> <!-- test: tests/verification/todo/specs.rs::the_event_sourced_todo_list_holds_the_same_stories -->

A story of what a client sees runs on any driver. A step that looks inside the model (history, events, states,
views, calls, sagas) makes the story one only `InMemory` runs, and `check_on` an app's driver does not compile:

```text
error[E0277]: `AppDriver<TodoApp>` cannot run a story that looks inside the model
```

What no single reply shows is checked with `holds(name, check)`: an `async` check that reads the system through a
`Probe`, which asks queries with what the story carries. <!-- test: tests/stories/specs/both.rs::the_crud_bank_holds_every_story -->

### Verifying a driver

`Verify::driver(&driver)` searches the commands it is given for the shortest sequence that breaks an invariant
(the same `async` checks `holds` takes) or "the system never dies". `.conforms_to(&reference)` sends every command
to a reference driver too, the model the system is meant to behave as, and fails on the first reply, rejection
or answer that differs: <!-- test: tests/verification/todo/invariants.rs::the_shortest_sequence_that_breaks_an_invariant_is_a_story --> <!-- test: src/verify/tests/driver.rs::a_reply_the_reference_does_not_give_is_a_divergence -->

```rust
# use alchemy_domain_test::driver::AppDriver;
# use alchemy_domain_test::prelude::*;
# use alchemy_domain_test::query::PageOptions;
# use alchemy_domain_test::story::{AsProvided, Probe, Violation};
# use todo_service::*;
async fn the_counts_add_up(probe: &mut Probe<'_, AsProvided>) -> Result<(), Violation> {
    let mut listed: Vec<Todo> = Vec::new();   // the todos, a page at a time
    let mut page = PageOptions::new().take(3);
    loop {
        let found = probe.query_page(Todos, (), page).await?;
        listed.extend(found.entries);
        match found.cursor {
            Some(cursor) => page = PageOptions::new().after(cursor).take(3),
            None => break,
        }
    }
    let done = listed.iter().filter(|todo| todo.done).count();
    let listed = Counts {
        open: i64::try_from(listed.len() - done).map_err(|error| error.to_string())?,
        done: i64::try_from(done).map_err(|error| error.to_string())?,
    };
    let counts = probe.query(TodoCounts, ()).await?;
    if counts == listed {
        Ok(())
    } else {
        Err(Violation::new(format!("TodoCounts answers {counts:?}, the todos listed are {listed:?}")))
    }
}
# #[story]
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let counted = AppDriver::<TodoApp>::new(Storage::CountedTable);

let commands = [
    act(AddTodo { id: "t-1", title: "milk" }),
    act(CompleteTodo { id: "t-1" }),
    act(RemoveTodo { id: "t-1" }),
];
Verify::driver(&counted)                    // the store that miscounts a second completion
    .commands(commands.clone())
    .invariant("TheCountsAddUp", the_counts_add_up)
    .depth(3)
    .run()
    .expect_err("TheCountsAddUp is broken");
Verify::driver(&counted)
    .commands(commands)
    .depth(3)
    .walks(0, 0)
    .conforms_to(&InMemory::new(todo_model()?))   // what the service is meant to answer
    .probe(TodoCounts, ())
    .run()
    .expect_err("it answers TodoCounts otherwise than its reference");
# Ok(())
# }
```

Each property broken is reported with the shortest sequence found that breaks it, as a story to paste. For a
divergence the story asserts what the reference answered, so it passes against the reference and fails against
the system: <!-- test: tests/verification/todo/conformance.rs::the_shortest_divergence_from_the_model_is_a_story_of_what_the_model_answers -->

```text
the system answers as its reference does is broken: they answer TodoCounts(()) differently
    the system    answered Counts { open: -1, done: 2 }
    the reference answered Counts { open: 0, done: 1 }
  The shortest sequence found that breaks it (3 commands: every shorter sequence was run), as a story, asserting what the reference answers:
    Story::new()
        .when(AddTodo { id: "t-1", title: "milk" })
        .replied(Todo { id: "t-1", title: "milk", done: false, added: 2026-01-01T00:00:00.000Z })
        .when(CompleteTodo { id: "t-1" })
        .replied(Todo { id: "t-1", title: "milk", done: true, added: 2026-01-01T00:00:00.000Z })
        .when(CompleteTodo { id: "t-1" })
        .replied(Todo { id: "t-1", title: "milk", done: true, added: 2026-01-01T00:00:00.000Z })
        .query(TodoCounts, (), Counts { open: 0, done: 1 })

  ✓ the system never dies: checked, looked at 243 times
  ✗ the system answers as its reference does: broken, looked at 243 times
  ✓ the reference never dies: checked, looked at 243 times
  39 sequences run: every sequence of up to 3 commands, and no walks
```

An invariant's probe is a `Probe<'_, AsProvided>`, which asks with what the run provided last, and the
counterexample ends with `.holds_as_provided(..)`, whose probe is the same: the check, written once as above,
pastes into the story as it is. A sequence a random walk finds is shrunk before it is reported, so no single
command of it can go. <!-- test: tests/stories/specs/both.rs::a_checks_probe_asks_with_what_the_run_provided --> <!-- test: tests/verification/todo/walks.rs::a_walk_finds_a_longer_sequence_and_it_is_shrunk -->
