Up: [README.md](../README.md)

## Systems that are not event-sourced

Beyond upstream (which has no counterpart of any of this section), a system that is not event-sourced (a CRUD
service over SQL, a hexagonal app's ports, an HTTP API) is specified and verified through what its clients do
and observe: its commands, their replies and rejections, and its queries. It declares them with this crate's
`Command` and `Query` traits, and is run behind a `Driver` (module `driver`). The todo service
(`examples/todo`, the `todo-service` crate) keeps its todos in a map, and has no aggregate, event or projection:

```rust
pub fn todo_driver<T: TodoStore + 'static>() -> HandlerDriver<TodoApp<T>> {
    DriverBuilder::new(TodoApp::<T>::default)                          // each session a fresh app
        .command::<AddTodo>(|app, add, _| add_todo(app, add))           // Exit<Todo, AddRejection>
        .command::<CompleteTodo>(|app, complete, _| complete_todo(app, &complete))
        .command::<RemoveTodo>(|app, remove, _| remove_todo(app, &remove))
        .query::<TodoById>(|app, id, _| todo_by_id(app, &id))
        .paged_query::<Todos>(TAKE, |app, (), page, _| todos(app, page))
        .query::<TodoCounts>(|app, (), _| todo_counts(app))
        .clock(TodoApp::set_clock)                                      // a spec's clock step, and Action::at
        .build()
        .expect("each command and query has one handler")
}
```

- **Drivers.** A `Driver` starts a fresh, isolated session per run (`start`), sends a command (`send`), asks a
  query (`query`, for a page when it is paged), each named by a `dynamic::Key`, and may set or move the clock; each operation is a future, so a
  driver can do real I/O, and ends as an `Exit` (`Die` for a defect: no handler, a broken transport). A
  `DriverBuilder` declares one from typed handlers, sync (`command`, `query`, `paged_query`, `clock`,
  `advance`) or `async` (`command_async`, ..., `new_async` for a session that does I/O to start). Any model is a
  driver as it is: `HostDriver::new(model)` (or `HostDriver::with(|| Host::builder(model).adapter(..))`) runs
  each session on a fresh `Host`, settling after every command, so one spec holds of both.
- **Specs.** A `Spec` (module `spec`) is given/when/then over only that: `setup(c)` (must be accepted),
  `when(c)` with `replied(r)` / `rejected(r)` (typed against the last `when`, and an unasserted rejection
  fails it, as a story's does), `provide(service)`, `clock(t)` / `advance(d)`, the query steps a story has
  (`query`, `query_is`, `query_rejected`, `query_page`, `query_rows`, `query_page_is`, `query_page_rejected`),
  and `holds(name, check)`: an `async` check that reads the system through a `Probe`
  (`probe.query::<Q>(input).await?`, `probe.query_page::<Q>(input, page)`), and fails the step with the `Violation`
  it returns (`?` makes one of a query not answered, `.into()` one of a message). A
  spec is a value: write it once in a function and run it on every driver (`check_on(&driver)`, `outcome_on`,
  or `run_on(..).await` on your executor). It fails as a story does, step by step, with no events section
  (`tests/todo/specs.rs`: the same specs hold of the service and of an event-sourced todo list):

```text
Query: TodoCounts(())
  expected Counts { open: 1, done: 1 }
  actual   Counts { open: 0, done: 2 }

  ✓ 1 Setup      AddTodo { id: "t-1", title: "milk" }
  ✓ 2 Setup      AddTodo { id: "t-2", title: "eggs" }
  ✓ 3 When       CompleteTodo { id: "t-1" }
  ✓ 4 Replied    Todo { id: "t-1", title: "milk", done: true, added: 2026-01-01T00:00:00.000Z }
  ✓ 5 When       CompleteTodo { id: "t-1" }
  ✓ 6 Replied    Todo { id: "t-1", title: "milk", done: true, added: 2026-01-01T00:00:00.000Z }
  ✗ 7 Query      TodoCounts(()): expected Counts { open: 1, done: 1 }
                                 got      Counts { open: 0, done: 2 }
    8 Holds      TheCountsAddUp
```

  `DynSpec` (module `dynamic`) is its erased face, naming commands and queries by name, for a system defined at
  run time. Either writes itself back as its steps (`Display`), each value in its `Debug` form.
- **Verifying a driver.** `Verify::driver(&driver)` runs every sequence of up to `depth` of the commands given
  (by increasing length), then seeded random walks, each on a fresh session, and looks for one that breaks an
  `invariant(name, check)` (the same `async` checks `holds` takes, checked on the fresh session and after every
  command and clock move) or "the system never dies" (a command, query or clock move that ends in a defect, or a
  handler that panics: always a failure, whatever `Deaths` says, as a death a model's sequence reaches is).
  `.conforms_to(&reference)` sends every command, and every clock move of `act(c).at(t)`, to a reference driver
  too (a `HostDriver` of the model the system is meant to behave as), asks both the probe queries given
  (`.probe::<Q>(input)`, `.probe_page::<Q>(input, page)`), and fails on the first reply, rejection or answer
  that differs, or on a reference that dies.

```rust
async fn the_counts_add_up(probe: &mut Probe<'_>) -> Result<(), Violation> {
    let counts = probe.query::<TodoCounts>(()).await?;  // and the todos, a page at a time: tests/todo/main.rs
    ..
}

let commands = [act(add("t-1", "milk")), act(complete("t-1")), act(remove("t-1"))];
Verify::driver(&counted_todo_service())                  // the store that miscounts a second completion
    .commands(commands.clone())
    .invariant("TheCountsAddUp", the_counts_add_up)
    .depth(3)
    .check();
Verify::driver(&counted_todo_service())
    .commands(commands)
    .depth(3)
    .walks(0, 0)
    .conforms_to(&HostDriver::new(todo_model()))
    .probe::<TodoCounts>(())
    .check();
```

  Each property broken is reported with the shortest sequence found that breaks it, as a spec to paste
  (`Breach::spec` is that `Spec`, to run): each command with what the system replied, ending with the step that
  fails against it (the invariant's `.holds(..)`, the command that died); for a divergence, with what the
  reference answered, so it passes against the reference and fails against the system (the second, above):

```text
the system answers as its reference does is broken: they answer TodoCounts(()) differently
    the system    answered Counts { open: -1, done: 2 }
    the reference answered Counts { open: 0, done: 1 }
  The shortest sequence found that breaks it (3 commands: every shorter sequence was run), as a spec, asserting what the reference answers:
    Spec::new()
        .when(AddTodo { id: "t-1", title: "milk" })
        .replied(Todo { id: "t-1", title: "milk", done: false, added: 2026-01-01T00:00:00.000Z })
        .when(CompleteTodo { id: "t-1" })
        .replied(Todo { id: "t-1", title: "milk", done: true, added: 2026-01-01T00:00:00.000Z })
        .when(CompleteTodo { id: "t-1" })
        .replied(Todo { id: "t-1", title: "milk", done: true, added: 2026-01-01T00:00:00.000Z })
        .query::<TodoCounts>((), Counts { open: 0, done: 1 })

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
  `DriverReport` holds each breach's `Spec`, whose values are shared, so unlike `Report` it is not `Send`.
- **A model as the reference.** A reference model in a test crate decides the service's commands as any
  aggregate does (`impl Handles<AddTodo> for TodoItem`), but cannot implement `Answers` for a query type of
  the service's crate. `ModelBuilder::query_by::<Q>(|input, ask| ..)` and
  `paged_query_by::<Q>(take, |input, page, ask| ..)` answer such a query with a closure that reads what `Ask`
  gives (`tests/todo/todo_model.rs` answers `TodoById`, `Todos` and `TodoCounts` from its aggregates'
  states). Values print as in a story's report: a `String` field's `"t-1"` is written `"t-1".into()` in Rust,
  and a `Timestamp` field as `Timestamp::parse("..").unwrap()`.

