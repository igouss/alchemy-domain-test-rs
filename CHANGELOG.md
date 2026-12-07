# Changelog

## Unreleased

- One rule names a block: by its value, in every call that names one, as story steps already did. Registering
  takes it (`.aggregate(Account)`, `.view(V)`, `.stream(St)`, `.decision(D)`, `.relation("Name", (Member, Seat),
  holds)`), as do `Effects` (`start(S, key, input)`, `saga(S, key)`, `wait(G)`, `wait_for(G, timeout)`,
  `view(V, key)`, `entries(St, key)`, `compact(&instance, C)`), `Run::signal(G, value)`, `World` (`instances(A)`,
  `view`, `views`, `emitted`, `entries`, `saga`), `Host` (`start`, `start_with`, `status`, `result`,
  `signal(S, key, G, value)`, `interrupt`, `view`, `entries`, `query`, `query_page`, `query_with`, `compact`,
  `compact_with`), `Probe::query`/`query_page`, `Verify::probe`/`probe_page`, `StreamWrites::append`/`replace`,
  `events_of(A)` and `Prove::new(Account)`. A type stays where a declaration lists what it relates to
  (`sources.from::<Account>()`, `waits.projection::<Ledger>()`), for a message whose value is its input when a
  call has none (`.rewrite::<ForgetOwner>()`, `.stub::<Score>()`), and for services. See "Conventions".
- Sagas and compactions are declared apart from their implementation, as queries are (upstream's `make` and
  `toLayer`): `Saga` declares name, input, output and rejection, and `Executes<S>` runs it, registered with
  `.saga(ExecuteTransfer, |r| ..)`; `Compaction` declares the aggregate and `rollup` (no `&self`), and
  `Compacts<C>` has `archive` and `after_events`, registered with `.compaction(BringForward, |r| ..)`.
  `saga::<S>()`, `saga_with`, `compaction::<C>()` and `compaction_with` are removed.
- A policy or projection, which nothing names, is registered by its factory alone, `.policy(|_| P)`,
  `.projection(|r| Ledger { .. })`: `policy::<P>()`, `policy_with`, `projection::<P>()` and `projection_with` are
  removed, and none needs `Default`.
- The todo example's `TodoApp` is no longer generic: its `Config` is a `Storage` (`Table` or `CountedTable`),
  opened as a `Box<dyn TodoStore>`; drivers are `AppDriver::<TodoApp>::new(Storage::Table)` and the like
  (`todo_service()` and `counted_todo_service()` are removed).
- Steps name blocks as upstream's do, by value: `.view(AccountSummary, "a-1", ..)`, `.view_is`, `.view_none`,
  `.emitted(V, key, ..)`, `.emitted_nothing`, `.emitted_is`, `.streamed(AccountCard, "sam-1", [..])`,
  `.streamed_nothing`, `.start(S, key, input)`, `.signal(S, key, G, value)` (upstream's argument order),
  `.saga(ExecuteTransfer, "t-1", ..)`, `.compact(&instance, BringForward)` (upstream's order, as `rewrite`),
  and every query step, `.query(AccountTotal, input, expected)` to `.query_page_rejected(Q, input, page)`,
  where they took the block as a type parameter (`.view::<AccountSummary>("a-1", ..)`). An operation's type is
  its input, so the steps about calls keep theirs (`.succeed::<Score>(..)`). A query's input, a saga's input
  and a signal's value take anything that converts into them (`.query(TodoById, "t-1", ..)`). A story writes
  its query steps back the same way (`.query(AccountTotal, ForAccount { .. }, ..)`, where it wrote
  `.query::<AccountTotal>(..)`).
- `.clock(at)` takes a `Timestamp` or its RFC 3339 text (`.clock("2026-01-02T09:00:00Z")`, or a date); text
  that is no time fails the step (`Clock: soon is not a time`), as the dynamic layer's did. `ClockAt` converts
  from `&str` and `String`. A verification's counterexample and a story's `Display` write the step as
  `.clock("2026-01-01T00:00:00.000Z")`, where they wrote `.clock(Timestamp::parse("..").unwrap())` (and
  `.clock(ClockAt::Invalid(..))` for text that is no time).
- `Story::with(steps)` adds a group of steps, a fn over a story written once and used by many (upstream's
  `asSam = Story.provide(CurrentActor, sam)`).
- A query's declaration is a unit type, apart from its handler, as upstream's declaration is apart from its
  `toLayer`: `struct AccountTotal;` implements `Query`, and a handler that holds the store implements
  `Answers<AccountTotal>` (or `AnswersPages<Q>` for a paged query), registered with
  `.query(AccountTotal, |r| LedgerTotals { store: r.shared() })` or `.paged_query(Q, make)`. One handler may
  answer several queries, and a handler may be of another crate than its query, so `query_with`,
  `paged_query_with`, `query_by` and `paged_query_by` are removed, and `query::<Q>()`/`paged_query::<Q>()`
  take the query and its handler's factory. The bank's handlers are `LedgerTotals` and `LedgerMovements`, the
  people model's `AddressBook`. `Host::query_page` takes any `PagedQuery`.
- An app carries its configuration: `App` declares `type Config` and `start(config: &Self::Config)`, and
  `AppDriver::new(config)` holds what each run's app starts from (a database's address, a pool, a fixture);
  every run still starts a fresh app. An app that needs nothing has `type Config = ()` and its driver is
  `AppDriver::default()`.
- One story, run on any driver. `Story` (module `story`, in the prelude) replaces `Scenario` and `spec::Spec`:
  `Story::new()` holds only steps, and the system is given once, at the end: `check_on(&driver)`,
  `outcome_on(&driver)` or `run_on(&driver).await`. The model runs in memory as a driver, configured where
  `Story` was: `InMemory::new(bank()).stub::<Score>()` (module `driver`, in the prelude; `stub`, `adapter`,
  `adapter_exit`, `stub_operation`, `adapt_operation`, `tracer`, `meter`, `telemetry`, `continuing`,
  `enforce_invariants`), so `Story::new(model).scenario()...check()` is now
  `Story::new()...check_on(&InMemory::new(model))`, and `Verify::new` takes the `&InMemory`. A story of what a
  client does and sees (`when`, `replied`, `rejected`, the queries, `provide`, `clock`, `advance`, `holds`) is
  a `Story<BlackBox, _>` and runs on every driver; a step that looks inside the model (`given`, `then`, a state,
  view, call, saga, rewrite, `when_as`, `provide_with`, `shred`, `reused`) makes it a `Story<WhiteBox, _>`,
  which only `InMemory` runs: `check_on` of any other driver does not compile (`Runs<WhiteBox>` is not
  implemented, and the error says why). A spec's `setup(c)` is `when(c)`: a rejection no step asserts fails the
  story, as it fails a story in memory (`Setup: OpenAccount was rejected with AlreadyOpen` is now `the command
  was rejected with AlreadyOpen, which no step asserts`, and the steps print as `When`). A story in memory runs
  as before on the model; one of only client steps asserts no committed event and no real external call, which
  no client sees. `holds` runs in memory too. `Breach::spec` is `Breach::story`, and a verification prints its
  sequence "as a story" headed `Story::new()` (it printed `story.scenario()`, and "as a spec" for a driver).
- `DynStory` (module `dynamic`) replaces `DynScenario` and `DynSpec`: `DynStory::new()` is a model's story
  (strict, as a `DynScenario` was), `DynStory::black_box()` one of what a client sees (as a `DynSpec` was), run
  with `run_on`, `outcome_on` or `check_on`, which fail with `Halt`.
- An application under test implements `driver::App` (`type Commands` and `type Queries` as tuples, `start`,
  and `set_clock` and `advance` if it controls its clock), and `driver::Sends<C>` for each command and
  `driver::Asks<Q>` for each query, as an aggregate implements `Handles`; each returns a future, an `async fn`
  for one that awaits I/O. `AppDriver<A>` runs it. They replace `DriverBuilder`, `HandlerDriver` and their
  handler closures; `HostDriver` is `InMemory`. A command or query the app does not list dies (`the app does not
  list the command C in its Commands`), and a clock step on an app that does not control its clock fails (`the
  driver does not control its clock: it cannot set it`). The todo service (`examples/todo`) is the worked example.

- `#[story]` (feature `derive`, in the prelude): inside the fn, impl or inline module it is on, a story writes its
  values' literals bare, as upstream's do: `DepositMoney { account_id: "a-1", amount: 100 }` where a `Str` and an
  `Int` are expected. A literal in a struct literal's field or a tuple struct's or tuple variant's constructor
  (`Some("sam")`), or in an array, tuple, reference or `vec![..]` there, becomes the type its place declares
  through `story::IntLiteral`, `StrLiteral` or `FloatLiteral` (`Int` from any `i64`, `Str`, `String`, `&str`,
  `Box`/`Rc`/`Arc<str>` and `Cow<str>` from a string, the primitives from themselves, `Redacted<T>` as its `T`);
  function and method arguments, patterns, const contexts and suffixed literals are left as written. It only
  rewrites: a test is `#[test] #[story]`. The derive crate depends on syn 3 for it.
- A verification's counterexamples are data: `story::ScriptStep` (a clock move, the state a prover's
  counterexample starts from, a `provide`, a `when` and what came of it, a call and its answer, a `then`, a
  death), each printing itself as the story's code, as before. `Rule::story`, `Stopped::story` and the prover's
  `Counterexample::steps` hold them where they held `String`s (`ScriptStep::command` reads the command a step
  sends), and `Stopped::property` is a `ModelProperty` (`Settles`, `ComesToRest`, `DefinesEveryCommand`,
  `AnswersEveryCall`, `NoSagaDies`, `NeverDies`) where it was a `&'static str`. `verify::prover::clock_step` is
  removed. A prover's counterexample that dies with a message of several lines prints each further line as a
  comment, as `Verify`'s own deaths do, where it printed them on the `.when` line.
- `StoryFailure` keeps the parts of a failure and writes them as its `Display`: `message()` is removed (use
  `to_string()`), `reason()` returns a `String`, `events()` names each stream by its `StreamRef` where it gave
  its `Account/a-1` text, and `StepReport::kind` is a `StepKind` (its `as_str()` and `Display` give the name
  printed before). A story with more orders of concurrent work than it checks now fails as other failures at its
  end do, listing its steps (each passed) and `✗ end` under its reason, where it printed the reason alone.
- A `holds` step's check and a driver verification's `invariant` return `Result<(), story::Violation>` where they
  returned `Result<(), String>`: `?` makes a `Violation` of a query the check asked that was not answered
  (`Unanswered`), and `.into()` or `Violation::new` one of a message. `Unanswered` no longer converts into a
  `String`.
- Typed rewrites name the variants they change, and typed projections the variants they consume, as upstream's
  rewrite `events` and projection `on` do: `Rewrite::CHANGES` and `Projects::ON`, each a `Variants<E>`
  (every variant by default) named with `variants![AccountEvent::Opened, AccountEvent::Noted]` (any path to a
  variant: `crate::events::AccountEvent::Opened`), which checks as it compiles that each is a variant of one enum
  and one of the tags it lists as its `message::VariantTags`. `#[derive(Message)]` implements `VariantTags` on
  an enum and reads its `tag` from it, so a variant named cannot carry another tag; an enum whose `Message` is
  written by hand cannot be named by `variants!` unless it implements `VariantTags` too (`Variants` and
  `variants!` are in the prelude). A rewrite's `event` is given only the events it changes, and it reaches a
  projection only through a variant the projection consumes, directly or through a view: a projection it does not reach need not follow it, where every typed
  projection of the aggregate had to. `Projects::consumes` is removed (`ON` replaces it), and so are the
  dynamic layer's `ProjectionSourceSpec::consumes` and `Consumes`, which only it used. `Rewrite::deletes()` is
  now `const DELETES: bool`, as upstream's `delete: true` is a fact of the rewrite, not of its input.
- Saga compensations (upstream's `withCompensation`): `cx.compensate(|cx| async move { .. }).await` registers the
  undo of a step a saga run has done. When the run is rejected, dies or is interrupted (including one
  interrupted as it returns its output), its compensations run last-first on the run's own task, with no wait
  of theirs interrupted, then the run ends as it would have; every one runs, and a compensation that dies
  ends the run `Died` with its defect, unless the run died of its own. Outside a saga run it ends the task with a defect. The bank example's transfer saga refunds the
  debit through one.
- A command can die in its decide, as upstream's `UnhandledCommand` does (Kernel.ts, Aggregate.ts, Model.ts): the
  dynamic layer's `Decide` (`CommandSpec::new`'s `decide`) answers `Result<Exit<Vec<Val>, Val>, Fault>`, where it
  answered `Result<Result<Vec<Val>, Val>, Fault>`, and an `Exit::Die` fails what sent the command with the defect
  and commits nothing. The wasm binding's command with no `decide` function now dies so (a story's step fails
  with `When: DefinitionError: Counter does not handle 'Remind'`) where it faulted the run `INVALID`.

- `Dialect::show` and `Dialect::brief` are given the model's `&Val` (and `Ended` carries `&Val`s) instead of a
  `&dyn Debug`, so a dialect can tell the values it writes apart by type. What a report shows that is not one of
  the model's values (a typed story's pattern, a service a story provides, a check the code holds) is written as
  its `Debug`, not through the dialect. `Check::matching` takes the pattern it shows as a `Val`. `Term` is no
  longer `#[non_exhaustive]`: a dialect names every term.
- A command's `target` (or a decision's `reads`) that faults halts the run, as any host callback's fault does,
  also where a story's `when` or a schedule resolves the command before sending it (it failed the step).
- wasm binding: the runtime routes every command by its `_tag` and calls `keyOf` as it routes it; the binding no
  longer resolves commands, sources or a decision's reads itself.
  - A `keyOf` that throws halts the run (`runStory` rejects `CALLBACK`) or the host, as any callback the runtime
    calls does. It was thrown as the story was read or the command sent, and `fx.send` could catch it.
  - A command nothing in the model decides fails its `When` step (`When: nothing in the model M decides C:
    ...`), is a `DEFECT` from a host's `send` or `schedule`, and ends the task of an `fx.send` or `fx.schedule`
    with that defect. It was `INVALID` (`the model M has no command C`).
  - A source the model does not have, and a decision's read of an aggregate it does not have, are the library's
    `DefinitionError` problems, listed with the model's others: `the policy P reacts to S, which is not an
    aggregate of the model` (was `..., which is not an aggregate or a view of the model`), and `the decision D
    reads: the model M has no aggregate A` (was `the decision D reads A, which is not an aggregate of the model`).
  - A decision's `keyOf` is called again as its `decide` and `reply` are, as upstream's Kernel calls it.

- `Verify` is generic over what it verifies: `Verify::new(&story)` is a `Verify<OfModel>` (the default, so
  `Verify` alone still names it) and `Verify::driver(&driver)` a `Verify<OfDriver<'_, D>>`, which replaces
  `DriverVerify`. `commands`, `depth`, `budget`, `walks`, `seed`, `run_async`, `run` and `check` are one set of
  methods for both, and both run the same search: the same sequences, counts, seeds and reports as before.
  `OfModel` and `OfDriver` are exported from `verify`; `verify::Found` is unchanged.

- Licensed under Apache-2.0, with the license text in `LICENSE` (shipped in both published crates).
- Minimum supported Rust version: 1.90 for `alchemy-domain-test` and `alchemy-domain-derive`. The example
  bank domain and the prover's tests need 1.91 (`Duration::from_hours`).
- Crate metadata for crates.io and docs.rs: description, keywords, categories, an explicit package
  `include` list, and a versioned path dependency on `alchemy-domain-derive`. The examples, the prover and
  the wasm binding are not published.
- The `derive` feature can be turned off: the crate builds with `--no-default-features`.
- Every public type implements `Debug`.
- The public error types `Halt`, `Unanswered`, `Defect`, `Refused` and the prover's `Unsupported`
  implement `std::error::Error` (and `Display`: a `Halt` reads as the story's failure does).
- Telemetry: `Meter::record` observes a `u64` instead of an `f64` (every histogram counts whole
  milliseconds or inputs), and `Recorder::histogram`/`histograms` return `u64`. A lag is never negative.
- Telemetry: `SpanName::parse` reads a span name back from its `Display`; `Recorder::named` and
  `Recorder::one` look spans up by it.
- wasm binding: a number of milliseconds, a count or a time that is not a safe integer (past ±(2^53 − 1),
  where a JS number no longer holds every integer exactly) is an `INVALID` error ("… is out of range: …")
  instead of being clamped to the largest; an `Advance` by such a number is an invalid advance. An integer
  the binding would hand to JavaScript past that bound (a time past it: the clock, or a deadline) is an
  `INVALID` error ("9007199254740992 is out of range: a JS number holds every integer only up to
  ±9007199254740991") instead of a rounded number; a policy's reaction or a compaction's `archive` it would
  be handed to dies with that message instead.
- `Int` arithmetic that overflows or divides by zero panics with a message of its own, the same on a
  concrete value and in a proof's death: "Int addition overflowed", "Int subtraction overflowed", "Int
  multiplication overflowed", "Int division by zero", "Int division overflowed", "Int remainder by zero",
  "Int remainder overflowed" and "Int negation overflowed" (was std's "attempt to add with overflow" and
  the like, which a debug build of plain `i64` code prints too).
- A `Timestamp` plus or minus a `Duration` of more milliseconds than an `i64` holds panics with "a
  Timestamp plus {duration:?} overflows" (or "minus"), instead of "attempt to add with overflow".
- `UnscheduleError` is a struct: its `kind` (an `UnscheduleErrorKind`: `AlreadyExecuted`, `AlreadyCancelled` or
  `NotScheduled`), the `stream` and the `command_id`. `Unscheduled` is gone. It, `Due` and `ScheduleReceipt`
  are defined in `effects` (`host` re-exports them).
- `AnswersPages` extends `PagedQuery` and no longer declares its own `type Row`.
- `ProjectionHandler::rewriter(source)` answers a `Rewriter` for each source the run's handler follows, or `None`;
  it replaces `follows` and `rewrite`.
- Host errors carry the typed problem: `SendError`, `QueryError`, `ScheduleError` and `SagaError` have a
  `NotInModel` variant for a command, query or saga the model does not have (was a `Defect` with the same text),
  and `Host::start`/`status`/`signal`/`interrupt` and the host's by-name reads and saga methods fail with
  `NotInModel` instead of `Defect`.
- `ViewSources`, `PolicySources` and `ProjectionSources` live where they are defined, at `view::`,
  `policy::` and `projection::` (and in the prelude); `model::` no longer re-exports them.
- `dynamic::Key` names a block: `Key::command::<C>()`, `Key::query::<Q>()` or `Key::named(name)`, with
  `name()` and `is::<T>()`. It replaces `driver::CommandRef` and `driver::QueryRef`: a `Driver` is sent a
  command and asked a query by a `&Key`.
- The sealed traits `DynHost`, `DynHostBuilder`, `DynEffects` and `DynStory` are gone: their methods are
  inherent methods of `Host`, `HostBuilder`, `Effects` and `Story`, under the same names, so no import is
  needed. `Host::rewrite_on` and `Effects::rewrite_on` take the rewrite's input by reference.
- `SendError::map_rejected` maps a send error's rejection. `BuildError` implements `From<Fault>`.
- Documentation: the README's sections are files under `docs/` (one per section, listed in the README's
  "Guide"), and the published crate ships `docs/`. The prover's, the wasm binding's and the conformance
  rig's READMEs and `conformance/RESULTS.md` are split the same way, into `prove/docs/`, `wasm/docs/` and
  `conformance/docs/`.
