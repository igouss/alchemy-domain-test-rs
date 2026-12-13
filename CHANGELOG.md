# Changelog

## Unreleased

The first release. `alchemy-domain-test` ports the testing framework of
[`@alchemy.run/domain`](https://alchemy.run/domain) (`Story` and `Verify`) to Rust, with the domain kernel a
story needs to run a model in memory; `alchemy-domain-derive` holds its macros.

### API

- The crate's root holds the vocabulary a domain and its tests write (`Aggregate`, `Command`, `Handles`, `Cx`, `View`, `Policy`, `Model`, `Story`, `#[story]`, `InMemory`, `Verify`, ..); `use alchemy_domain_test::prelude::*;` brings it, and none of the modules.
- Everything else has one home, a module named for its concept (`query`, `stream`, `saga`, `verify`, `model`, ..), and every public item has one path.
- A derive comes with its trait: `Message`, `Symbolic`, `Block`, `Command`, `View` and `Policy` at the root, `query::Query`, `projection::Projection`, `stream::Stream`, `saga::{Saga, Signal}` in their modules.
- What a user's helper names in its signature is nameable (`context::{Carries, Context}`, `read::Validates`, `model::Instance`); the erased layer, the symbolic backend, the prover's interface to `Verify` and the traits met only as bounds (which reach of story a driver runs) are not public.
- No function of the crates fails with bare text: each failure is a type that says where it comes from, and a check a story runs fails with a `story::Violation` (`query_is`, `query_page_is`); what `provide_with` computes fails with any `Box<dyn Error + Send + Sync>`, which `?` and `.into()` make from any error or text.
- What a host, a call or a story fails with is `Send + Sync` (`HostError<R>`, `Exit<O, R>` and `saga::SagaStatus<O, R>` for `Send + Sync` `O` and `R`, `story::StoryFailure`, `Defect`): it crosses `tokio::spawn`, and an error among them goes into `anyhow`. `Defect::with_value` takes any `Send + Sync` value.

### The domain kernel

- Aggregates (`Aggregate`, `Handles<C>`, invariants and transitions over the `aggregate::Step` a command took), and decisions across instances.
- Views, projections and streams (`stream::{Stream, Entry, StreamWrites}`), queries answered in one result or in pages (`paged_query`).
- Policies, and sagas with compensations, signals, interrupts and schedules; external operations a story stubs or answers.
- A policy or a saga sends a command under an id of its own (`Effects::send_as`): sent again, it is answered its first receipt; another command under the id fails with `aggregate::Refused::CommandIdReused`.
- Rewrites and compactions of recorded events.
- Sealed values (`Sealed<T>`) and a vault whose shredded key leaves every copy unreadable; `Effects::seal` and `Effects::settle` for server code.
- Request contexts: a command, a query, a view or a stream declares what its middleware provides (`type Context`), and `decide` and a handler read it typed.
- A block is named once, by its type (`Block::NAME`), and registered by value (`.aggregate(Account)`, `.saga(ExecuteTransfer, make)`).
- `build` returns every definition problem at once in a `DefinitionError`, upstream's `DuplicateName`, `ImplementedTwice` and `UnknownWait` among them. A problem names a block whose kind varies as one `model::BlockRef { kind, name }`, its kind one the place allows (`BlockKind`, `Consumer`, `Decider`, `OnAggregate`), as a `NotInModel` (and so `HostError::NotInModel`) names the block the model lacks.
- `Timestamp` holds an `Int` of milliseconds, symbolic in a proof.

### Declarations

- `#[derive(Command)]`, `Query`, `View`, `Projection`, `Stream`, `Policy`, `Saga` and `Signal` write a block's trait from its attribute, each type it leaves out at its default.
- A derive refuses a default written out (`context = ()`, `rejection = Infallible`), a key it does not take, or one given twice, as a compile error at the token.
- A list that names a source the block does not fold, react to, project or follow the rewrites of, or a type that is not a stream, is refused at the list the attribute writes (`sources(Account, Transfer)`), naming the type: `` `Balances` does not fold `Transfer` ``; a list written by hand is refused the same way.
- `#[derive(Message)]` tags a struct with its name and an enum with its variant's, or with `#[message(tag = "..")]`; `variants!` names variants.
- `#[derive(Symbolic)]` reads its item with syn and reports what it cannot derive at the token; `#[symbolic(range = ..)]` narrows an integer.
- A derive's expansion names only what a user can write.

### Stories

- `Story::new()` given/when/then steps run on a driver (`check_on`, `outcome_on`, `run_on`); a failure prints the story with each step marked.
- On `InMemory` a story runs every order of concurrent work that can matter, and fails on any event, rejection, call or defect it does not account for.
- `rejected` and `replied` type-check against the last `when`; `then` takes events with `any_order` and `in_order` groups.
- A story carries its request context in its type (`Story<Reach, Last, Carried>`): a step of what declares a context the story does not carry does not compile.
- `#[story]` writes a literal as the type its place declares (`DepositMoney { account_id: "a-1", amount: 100 }`).
- A story prints as code that pastes back and runs: every step is a `ScriptStep`, written by one printer; a stub's answer is a `ScriptStep::Succeed` or a `ScriptStep::Fail`, and a check is a `ScriptStep::Holds` whose `story::Probing` says which of `holds` and `holds_as_provided` it is.
- A `BlackBox` story runs unchanged on the model in memory and on an application; one that looks inside the model is `WhiteBox`, which only `InMemory` runs.

### Verification

- `Verify` checks a model's rules over every sequence of the commands given, up to a depth or a budget, or by seeded walks.
- Its rules: invariants, transitions, relations, `eventually` and `sometimes`, and that every command is defined, every call answered, no saga dies, the model settles and never dies.
- A broken rule is reported with the shortest sequence found, as a story that pastes into a `#[test] #[story]` fn.
- Each command is sent with each value `Verify::provide` gives of the contexts it declares.
- `Verify::driver` checks a driver: invariants read through queries, that it never dies, and conformance to a reference driver.
- `Verify` returns one `Report`, read through methods, whether it checked a model or a driver.
- Every rule is written in `rule!`, which keeps its text; a lock file keeps each rule, so one that changes or weakens fails.
- Model rules read the model through `World`: instances, events, views, streams, saga runs, the vault and the clock.

### The prover (feature `prove`)

- `prove::Prove`, which `Verify::prove` takes, executes an aggregate's `decide` and `evolve` symbolically over `Int` and `Str` with z3, proving its invariants and transitions for every input. `Proof::assumptions` lists all it takes for granted, the commands being those the aggregate lists and a `Sealed<T>` sealed among them.
- A rule it proves stands `Proved`; what it cannot follow ends the exploration as incomplete or the path as unsupported instead of dying, and the library prints nothing.
- `Sealed<T>` is `Symbolic` for a `Symbolic` `T`.

### Reads

- A view or a stream that declares a context or a rejection judges each client's read, itself or through the validator it is registered with (`read::Validates`, `.view(V.validated_by(make))`); without one it does not compile.
- A story's `read`, `peek` and their `_none` and `_rejected` forms, and a host's `view_as`, `peek_as` and `entries_as`, are judged so.
- A read of a block the model does not hold finds nothing, and the rule, handler or task that made it dies of it.

### Drivers and hosts

- `InMemory` runs a model; `driver::App`, with a `Sends<C>` per command and an `Asks<Q>` per query, and `AppDriver` run an application that is not event-sourced. Their methods are written as `async fn`s that await the application's own I/O.
- `host::Host` runs a model outside a story: commands, policies, sagas, schedules, reads, queries, rewrites and compactions; its calls fail with one `HostError<R>`.
- Telemetry: the spans and metrics upstream records, through `Tracer` and `Meter`, with an in-memory `Recorder` to assert on them.

### The JavaScript binding (feature `wasm`)

- It defines models at run time, to run upstream's own JavaScript tests against this runtime; `conformance/RESULTS.md` lists the results. The conformance run reads upstream's tests from the checkout `ALCHEMY_REPO` names, which has no default.

### Examples

- `bank_domain`, `people_domain` and `todo_service` are the domains the tests and guides use; `bank()` and `people()` return `Result<Model, DefinitionError>`.

### Packaging

- Apache-2.0. MSRV 1.95. Features: `derive` (on by default), `prove` (the prover, with z3) and `wasm` (the JavaScript binding).
- `cargo xtask gates` runs every check the repository holds a change to; CONTRIBUTING.md says what each one pins. No tracked file holds a user's home directory.
- The crate's documentation opens with a model, a story and a verification; the guides in `docs/` say why the pieces are as they are and how they fit, each with a worked example run as a doctest.
- Every public type, trait, function and macro has an `# Examples` section run as a doctest, its own or the one of its module or of an item its doc links to, which then shows it in code: an error matched, a receipt read, a span asserted on. Those no example shows are listed with why in `[examples.unshown]` of `xtask/expected.toml`, which `cargo xtask gates` counts. The item docs say what the signatures cannot.
- `cargo xtask gates` pins the size of every markdown file but this changelog and the conformance run's record, so a guide that grows does so by a committed choice, and fails a public item without an example that ran.

### Differences from upstream

See [docs/what-is-not-ported.md](docs/what-is-not-ported.md) and [docs/beyond-upstream.md](docs/beyond-upstream.md).
