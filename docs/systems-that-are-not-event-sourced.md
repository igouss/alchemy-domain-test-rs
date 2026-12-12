Up: [README.md](../README.md)

## Systems that are not event-sourced

Beyond upstream (which has no counterpart of any of this section), a system that is not event-sourced (a CRUD
service over SQL, a hexagonal app's ports, an HTTP API) is specified and verified through what its clients do
and observe: its commands, their replies and rejections, and its queries. It declares them with this crate's
`Command` and `Query` traits, and is driven through its own ports as an `App` (module `driver`). The todo
service (`examples/todo`, the `todo-service` crate) keeps its todos in a table, the one its configuration
chooses as it starts, and has no aggregate, event or projection:

```rust
pub enum Storage { Table, CountedTable }               // which store it opens, chosen as it starts

impl App for TodoApp {
    type Config = Storage;                                // what its driver starts each run's app from
    type Commands = (AddTodo, CompleteTodo, RemoveTodo);  // each with its Sends impl
    type Queries = (TodoById, Todos, TodoCounts);         // each with its Asks impl

    fn start(storage: &Storage) -> impl Future<Output = Result<TodoApp, Defect>> {  // each run of a story a fresh app
        ready(Ok(TodoApp { store: storage.open(), now: START }))  // an empty store of the kind it says
    }

    fn set_clock(&mut self, at: Timestamp) -> impl Future<Output = Result<(), Defect>> { .. }  // a clock step, Action::at
    fn advance(&mut self, by: Duration) -> impl Future<Output = Result<(), Defect>> { .. }
}

impl Sends<AddTodo> for TodoApp {
    fn send(&mut self, add: AddTodo, _: &Services) -> impl Future<Output = Exit<Todo, AddRejection>> {
        ready(if add.title.is_empty() {
            Exit::Failure(AddRejection::EmptyTitle)
        } else ..)
    }
}

impl Asks<Todos> for TodoApp {
    fn ask(&mut self, (): (), page: &PageOptions, _: &Services) -> impl Future<Output = Exit<Page<Todo>, Never>> {
        let take = TAKE.clamp(page.take);                  // two a page, three at most
        ..                                                  // the page, its cursor the last id while more follow
    }
}

let service = AppDriver::<TodoApp>::new(Storage::Table);  // the service as it ships
let counted = AppDriver::<TodoApp>::new(Storage::CountedTable);  // the store that miscounts
```

- **Apps and drivers.** An `App` lists the commands it takes and the queries it answers, as tuples, each with
  its `Sends<C>` or `Asks<Q>` impl (a command listed without one does not compile); its methods return
  futures, so an app does real I/O where it awaits: an app with I/O writes `async fn`s, and one with nothing to
  await, as the todo service, returns its answer at once with `std::future::ready`. `start` makes a fresh,
  isolated one per run (an empty store, a new schema) from the app's `Config`, which its driver holds
  (`AppDriver::new(config)`: a database's address, a pool, a fixture; `()` for an app that needs none), and
  fails the story before any step when it cannot. An app that does not control its clock leaves
  `set_clock` and `advance` out: a story's `clock` or `advance` step fails on it, saying so. `AppDriver<A>`
  runs it as a `Driver`, the erased seam every story and verification runs on: it starts a session per run
  (`start`), sends a command (`send`), asks a query (`query`, for a page when it is paged), each named by a
  `dynamic::Key`, and may set or move the clock; each operation is a future, and ends as an `Exit` (`Die` for
  a defect: a command the app does not list, a broken transport). Any model is a driver as it is:
  `InMemory::new(model)` runs it in memory, so one story holds of both.
- **Stories of what a client sees.** A `Story` of what a client does and sees runs on any driver: `when(c)` with
  `replied(r)` / `rejected(r)` (typed against the last `when`; a rejection no step asserts fails the story),
  `provide(service)`, `clock(at)` / `advance(d)`, the query steps (`query`, `query_is`, `query_rejected`,
  `query_page`, `query_rows`, `query_page_is`, `query_page_rejected`), and `holds(name, check)`: an `async`
  check that reads the system through a `Probe` (`probe.query(Q, input).await?`,
  `probe.query_page(Q, input, page)`), and fails the step with the `Violation` it returns (`?` makes one of a
  query not answered, `.into()` one of a message). A step that looks inside the model (`given` history, `then`
  events, states, views, calls, sagas) makes the story one only `InMemory` runs, and `check_on` of an app's
  driver does not compile:

```text
error[E0277]: `AppDriver<TodoApp>` cannot run a story that looks inside the model
```

  A story is a value: write it once in a function and run it on every driver (`check_on(&driver)`,
  `outcome_on`, or `run_on(..).await` on your executor). On a driver it fails step by step, with no events
  section (`tests/verification/todo/specs.rs`: the same stories hold of the service and of an event-sourced todo list); in
  memory, it asserts no committed event and no real external call, which no client sees:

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
  run time (`DynStory::black_box()` asserts what a client sees, `DynStory::new()` all a model's story does).
  Either writes itself back as its steps (`Display`), each value in its `Debug` form.
- **Verifying a driver.** `Verify::driver(&driver)` runs every sequence of up to `depth` of the commands given
  (by increasing length), then seeded random walks, each on a fresh session, and looks for one that breaks an
  `invariant(name, check)` (the same `async` checks `holds` takes, checked on the fresh session and after every
  command and clock move) or "the system never dies" (a command, query or clock move that ends in a defect, or a
  handler that panics: always a failure, whatever `Deaths` says, as a death a model's sequence reaches is).
  `.conforms_to(&reference)` sends every command, and every clock move of `act(c).at(t)`, to a reference driver
  too (the model the system is meant to behave as, `InMemory::new(model)`), asks both the probe queries given
  (`.probe(Q, input)`, `.probe_page(Q, input, page)`), and fails on the first reply, rejection or answer
  that differs, or on a reference that dies. `.provide(value)` gives what the system is sent: a driver that knows
  its commands' types (`InMemory` and `AppDriver` do, through `Driver::declares`) sends each act with each
  value given of each request context its command declares, and fails, as a model's verification does, on a
  context a command declares with no value given (and on a service no command declares given more than once:
  only a command's context is tried with each value). Queries, and commands that declare none, are sent with the
  values provided last, the first of each to begin with; a counterexample provides each value before the step
  that needs it. A value no command declares is not refused, as a model's verification refuses it: an app
  reads any service it is given. A driver that does not know its commands' types (`declares` is `None`, the
  default of a hand-written `Driver`) sends everything with every value given, the last of a type winning.

```rust
async fn the_counts_add_up(probe: &mut Probe<'_>) -> Result<(), Violation> {
    let counts = probe.query(TodoCounts, ()).await?;  // and the todos, a page at a time: tests/verification/todo/mod.rs
    ..
}

let commands = [
    act(AddTodo { id: "t-1", title: "milk" }),
    act(CompleteTodo { id: "t-1" }),
    act(RemoveTodo { id: "t-1" }),
];
Verify::driver(&counted)                                 // the store that miscounts a second completion
    .commands(commands.clone())
    .invariant("TheCountsAddUp", the_counts_add_up)
    .depth(3)
    .check();
Verify::driver(&counted)
    .commands(commands)
    .depth(3)
    .walks(0, 0)
    .conforms_to(&InMemory::new(todo_model()))
    .probe(TodoCounts, ())
    .check();
```

  Each property broken is reported with the shortest sequence found that breaks it, as a story to paste
  (`Breach::story` is that `Story`, to run): each command with what the system replied, ending with the step that
  fails against it (the invariant's `.holds(..)`, the command that died); for a divergence, with what the
  reference answered, so it passes against the reference and fails against the system (the second, above):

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

  By increasing length, the first sequence found is a shortest one among those of the commands given. One a walk
  finds is shrunk before it is kept (its commands left out a half, a quarter, ... then one at a time, as long as
  what is left still breaks the same property, each try on fresh sessions), so no single command of it can go;
  the report says which (`Found::Searched`, or `Found::Walk` with the walk and its length before). The same
  seed runs the same walks and gives the same report. The last line says what was covered: the sequences run,
  the longest length run in full, the walks and their seed, and the runs it took to shrink. A sequence ends at a
  death; after a divergence it goes on against the system alone. A budget (`budget`, of sequences of up to
  `depth`) that runs out, a session that does not start, or no commands given fail it as not done.
  `DriverReport` holds each breach's `Story`, whose values are shared, so unlike `Report` it is not `Send`.
- **A model as the reference.** A reference model in a test crate decides the service's commands as any
  aggregate does (`impl Handles<AddTodo> for TodoItem`), and answers the service's queries with a handler of
  its own, as any model does (`impl Answers<TodoById> for TodoItems`, registered with
  `.query(TodoById, |_| TodoItems)`: `tests/verification/todo/todo_model.rs` answers `TodoById`, `Todos` and `TodoCounts`
  from its aggregates' states). A breach's story pastes into a `#[story]` and runs (see "Stories").

