# Changelog

## Unreleased

The first release. `alchemy-domain-test` ports the testing framework of
[`@alchemy.run/domain`](https://alchemy.run/domain) (`Story` and `Verify`) to Rust, with the domain kernel a
story needs to run a model in memory; `alchemy-domain-derive` holds its macros.

### What 0.1.0 offers

- **A domain kernel**: aggregates (`Aggregate`, `Handles<C>`, invariants and transitions), decisions across
  instances, views, policies, sagas (with compensations, signals, interrupts and schedules), projections and
  streams, queries (single and paged), external operations, rewrites and compactions, sealed values and a test
  vault (`Sealed::plain` and `Sealed::in_test` take anything that converts into the sealed type:
  `Sealed::plain("c-1", "1 Main St")` for a `Sealed<Str>`), and request contexts: a command or a query declares
  what its middleware would provide (`type Context`, a `RequestContext` or a tuple of them), `decide` and a query's
  handler read it typed (`cx.context()`, `ask.context()`), and a story that sends, asks or reads one without carrying what it declares does not compile, where a host's call dies, naming it. A block is named by its value (`.aggregate(Account)`,
  `.saga(ExecuteTransfer, make)`); `build` returns every definition problem at once in a `DefinitionError`.
- **Stories**: `Story::new()` given/when/then steps, run at the end on a driver (`check_on`, `outcome_on`,
  `run_on`). On the model in memory (`InMemory`) a story runs every order of concurrent work that can matter and fails on
  any event, rejection, external call or saga defect it does not account for; a failure prints the story with
  each step marked. Steps name blocks by value as upstream's do, and `rejected`/`replied` type-check against
  the last `when`. A `then` lists events and `any_order`/`in_order` groups together in a tuple, as upstream's
  `then(ref, [anyOrder(..), new Recorded()])`: `then(&all, (any_order([..]), Recorded { .. }))`.
- **A story carries its request context in its type** (`Story<Reach, Last, Carried>`, as axum's `Router<S>`):
  a `when`, query, read or peek, or a `holds` check's query, of what declares a context the story does not carry
  is a compile error (`DepositMoney` needs `.provide(CurrentActor)` before it). Two contexts are provided as one
  value, their tuple or an `impl Carrier`: see [the steps](docs/story-steps-orders-and-reports.md).
- **A derive refuses a default written out**: `context = ()` and `rejection = Infallible` on a `Command`, a `Query`,
  a `View` or a `Stream`, and a `Saga`'s `rejection = Infallible`, are refused ("is the default: omit it").
- **A saga run is given nothing of what starts it**, as upstream's (`Host::start_within` takes a span alone); `holds_as_provided` takes an invariant's check as it is.
- **A derive's expansion names only what a user writes** (`type Sources = (Account,);`, `Message::VARIANTS`, `Literal<L>`), as `cargo xtask derive-paths` checks.
- **`#[story]`**: inside the item it is on, a literal in a struct literal's field or a constructor's argument is
  written as the type that place declares (`DepositMoney { account_id: "a-1", amount: 100 }` for a `Str` and an
  `Int`), through `Literal`; an array there is written as the collection its place declares (an array or a
  `Vec`). It only rewrites: a test is `#[test] #[story]`. Every story in the crate's tests, doc
  examples and guide is written this way.
- **`Verify`**: rule verification over every sequence of the commands given, up to a depth or a budget, or by
  seeded walks: invariants, transitions, relations, "every command is defined", "every call is answered", "no
  saga dies", "the model settles", "comes to rest" and "never dies". A broken rule is reported with the
  shortest sequence found, printed as a story that pastes into a `#[test] #[story]` fn and runs. Each command is
  sent with each value `Verify::provide` gives of the request contexts it declares, and the story provides the ones
  it was sent with before it, as one value: one alone, or their tuple (a context is a `RequestContext`); a context declared
  with no value, or given and declared by no command, fails the verification. `Verify::driver` does the same over
  a driver (`InMemory`, or `AppDriver`), which knows its commands' types, and its story provides
  only what a story carries. A rule a prover proves stands `Proved`; a lock file keeps each
  aggregate's rule as what it means, so a rewrite that weakens one fails, and a model's own rule as it is written.
- **A prover** (feature `prove`: `prove::Prove`, which `Verify::prove` takes): symbolic execution of an aggregate's `decide` and
  `evolve` over `Int` and `Str` with z3, proving its invariants and transitions for every input.
- **Systems that are not event-sourced**: an application implements `driver::App` with a `Sends<C>` per
  command and an `Asks<Q>` per query, and `AppDriver` runs it. A story of what a client does and sees
  (`BlackBox`) runs unchanged on the model in memory and on the app; a step that looks inside the model makes
  it `WhiteBox`, which only `InMemory` runs, checked as it compiles. `Verify::driver` checks invariants read
  through queries (a `Probe<'_, AsProvided>`), that the system never dies, and conformance to a reference driver.
- **A JavaScript binding** (feature `wasm`): it defines models at run time on the erased layer the typed API is
  built on, to run upstream's own JavaScript tests against this runtime; `conformance/RESULTS.md` lists the results.
- **One engine, crate-private**: the erased layer, the prover's interface to `Verify` and the symbolic backend are
  not public. Proofs are in `prove` (`Proof`, `Verdict`, `Gap`), `Unproved` in `verify`, and `cargo xtask gates`
  fails on a public item whose path goes through a module that is not public.
- **Who reads a view or a stream**: a `View` or a `Stream` declares the request context a client's read is sent
  with and what refuses one (`#[view(context = .., rejection = ..)]`; `()` and `Infallible` for anyone), and one that
  declares either is registered with its validator (`read::Validates`; upstream's
  `toLayer(validate)`): `.view(V)` when it judges its own reads, `.view(V.validated_by(make))` otherwise (see
  docs/views.md); without one it does not compile, and a model the wasm binding defines without its validator
  is refused with `UnvalidatedRead`. A client's read is judged: `Host::view_as`, `peek_as`, `entries_as` (a refusal is
  `QueryError::Rejected`) and a story's `read` / `read_none` / `read_rejected` and `peek` / `peek_none` /
  `peek_rejected` steps (a key no event reached reads as nothing, as upstream's read answers `null`), each in a
  `Domain.validate` span (`domain.read`, `domain.mode`); a story's read without the context it declares does not
  compile, and a host's dies, naming it.
  The example bank guards its reads as upstream's does:
  `must_own` on `AccountSummary`, `Statement`, `AccountTransfers` and `AccountCard`, the requester on
  `TransferStatus`, agents alone on `AccountActivity`, and a customer's own `CustomerDashboard` (`Statement` and
  `AccountTransfers` keep the account's owner, `OwnedBy`, as their state).
- **Model rules** read the model through `World`: each aggregate's instances and their states, every event they
  hold (`World::events`), views and what they emitted, streams' entries, saga runs, the vault and the clock. A
  read names its block by type: a read of a type of the same name that is not the model's block, or of a block
  the model does not hold, finds nothing, and the rule or the query handler that made it dies of it (`Verify`
  stops with the rule's death, the query dies), where upstream's types refuse it.
- **A model outside a story**: `Host` sends commands, runs policies and sagas, schedules, reads views and
  queries, and rewrites and compacts, in memory.
- **A policy's or a saga's reads** through `Effects` (`state`, `view`, `entries`) are `async`: a read of a block
  the model does not hold under the type's name ends the task with a defect naming it, as a send of a command the
  model lacks does. A `Host`'s reads return `Result<_, NotInModel>`.
- **Every rule** is a closure written in `rule!`, which keeps its text: a model's (`invariant`, `relation`,
  `eventually`, `sometimes`: `.invariant("NoNegativeCount", rule!(|world| ..))`), an aggregate's
  (`Invariant::new("NeverOverdrawn", rule!(|account| ..))`, `Transition::new`) and a decision's
  (`DecisionTransition::new`); a JavaScript rule the wasm binding defines keeps its own text. A
  lock keeps every rule as it is written, as upstream's lock keeps each rule's source, and an aggregate's rule a
  prover reads as what it means too (under `means`); one no prover reads whose text changed (but for what a
  formatter changes) fails.
- **The story `Verify` prints** of a sequence follows each step with what it committed on each instance
  (`.then(&Purse::at("a"), [..])`), as upstream's does, whether or not the sequence answered a call. A typed
  story's `Display` writes the steps such a story has (`.when`, `.provide`, `.clock`, a `.then` of events,
  `.then_nothing`, an answer, a call) with the same printer, so a printed story, pasted, writes itself back as it
  printed. A call step is one, `call::<Op>(expected)` (and `call_as`), as a read is: the arguments match `expected`,
  these or a pattern (`Matches`) of some (upstream's `partialArgs`), written back through its `Debug` form. Every other
  step a story's `Display` writes as code (`when_as`, a `.rejected` apart from its command, `replied`, the query
  steps, `clock` text, `advance`, `holds`) is a `ScriptStep` too (`WhenAs`, `Rejection`, `Replied`, `Query` with
  what it `Expects`, `ClockText`, `Advance`, `Holds`): one printer writes every story.
- **Telemetry**: the spans and metrics upstream records, through `Tracer` and `Meter`, with an in-memory
  `Recorder` to assert on them.
- **Tags**: `#[derive(Message)]` tags a struct with its name and an enum with its variant's, or with the tag
  `#[message(tag = "TrialStarted")]` gives, as serde's `rename`; `Message::VARIANTS` lists each variant's
  name and tag, and `variants!` names variants by name while the runtime keys them by tag. An empty tag
  (`#[message(tag = "")]`) is a compile error.
- **The derives read their item with syn**: `#[derive(Symbolic)]` reports what it cannot derive as a compile
  error at the token: a union, a `#[symbolic(..)]` key other than `range = ..` or `default`, a `range` that is
  not a range, `default` with a value, `range` and `default` on one field, or the attribute on a type or a
  variant rather than a field.
- **Transitions over the step**: a `Transition` reads the `aggregate::Step` a command took (`before()`, `after()`,
  `command::<C>()`, `events()`, `get::<T>()`) as a `DecisionStep` does; `Verify` holds it to every
  step that records an event, the prover gives it the command and contexts `decide` gets (any value of each one
  the command declares), and a lock keeps what it reads.
- **Sealed values in proofs**: `Sealed<T>` is `Symbolic` for a `Symbolic` `T` (any subject, any value, sealed; a
  state that holds a plain one is not one its type allows), and its subject is a `Str`
  (`Sealed::subject() -> &Str`; `plain`, `in_test` and `Effects::seal` take `impl Into<Str>`). The example
  bank's `ContactDetails.AnAddressIsSealedForItsCustomer` is proved, as upstream's is.
- **A lock reads a transition over the events**: a rule that reads `step.events()` is locked by what it reads, the
  events being what `decide` records for the step's command from `before` (`Services::with_shared` adds a
  service already shared). Shapes of a rule that mean the
  same are written once in its lock (`shape 0 1`). A prover makes a command's contexts with
  `SymbolicContext::fresh`, provides them (`provide`) and hands `decide` their reference (`of`,
  `Cx::with_context`).
- **Declarations say only what differs**: `#[derive(Command)]`, `#[derive(Query)]`, `#[derive(View)]`,
  `#[derive(Projection)]`, `#[derive(Stream)]`, `#[derive(Policy)]`, `#[derive(Saga)]` and `#[derive(Signal)]`
  write a block's trait from its attribute, each type it leaves out at its default: a command's
  `#[command(context = CurrentActor, rejection = DepositRejection, reply = Balance)]` (`()`, `Infallible`, `()`), a
  query's `#[query(input = .., output = .., rejection = .., context = .., waits(projection = Ledger))]` (`()`,
  `()`, `Infallible`, `()`, nothing), or a paged query's `rows = ..` in place of `output` (upstream's `paged: true`:
  it answers a `Page` of them, its `Query::Paging` is `Paged`, and `ModelBuilder::query` refuses it at compile
  time, saying to register it with `paged_query`), a view's `#[view(state = .., event = .., sources(Account), context = .., rejection
  = ..)]` (`()`, `Infallible`, none, `()`, `Infallible`), a stream's `#[stream(event = .., context = .., rejection = ..)]`,
  a projection's `#[projection(sources(..), rewrites(..), writes(..))]`, a policy's `#[policy(sources(..))]`, a
  saga's `#[saga(input = .., output = .., rejection = ..)]` (`()`, `()`, `Infallible`) and a signal's
  `#[signal(value = ..)]` (`()`). A key it does not take, one given twice, or a stream's missing `event` is a
  compile error at the token.
- **Every block is named once, by its type**: its name is `block::Block::NAME`, which each declaration's derive
  writes, and `#[derive(Block)]` for an aggregate, a rewrite or a compaction, whose trait is implemented by hand
  (`#[block(name = "..")]`, as `name = ".."` in a declaration's attribute, keeps a stored name apart from the Rust
  name). A command's name is its tag, so the two never differ, and a decision is named after its command, as
  upstream's is (`DecisionSpec::new` takes the command's name alone). A hand-written impl names its block with
  `impl Block`.
- **One decider per command**: two blocks that decide one command are upstream's `ImplementedTwice` (`Deposit
  is implemented by Account and by the decision Deposit`; two decisions of one command: `TransferMoney is
  implemented by the decision TransferMoney and by another decision`), and an aggregate that lists a command twice
  is `ListedTwice` (`Twins lists Deposit twice`).
- **Streams have their own module**: `stream::{Stream, Entry, StreamWrites}`, beside `projection`.
- **One vocabulary for what handlers read**: views' and projections' handlers read a `Fold` (with its key's
  `position`), views' and streams' validators are `read::Validates`, a paged query's sizes are
  `AnswersPages::DEFAULT_TAKE` and `MAX_TAKE`, and what cannot happen is `std::convert::Infallible`.
- **The API is what a user names**: `Name`, `StreamRef`, `Origin` are `block`'s, `ClockAt` `time`'s; a trait only a
  bound names (`Context`, `Source`, ..) is unimportable, as are the binding's by-name methods; one home each.
- **Time**: `Timestamp` holds an `Int` of milliseconds, symbolic in a proof; `Timestamp::start_of_day` is
  midnight UTC of its day (the example bank's daily withdrawal limit counts from it).
- **Sealing in server code**: `Effects::seal(subject, value)` and `Effects::settle(value)` are associated
  functions: neither reads anything of the run its effects belong to.
- **The example domains**: `bank()` and `people()` return `Result<Model, DefinitionError>`, as `build` does;
  `TransferEvent` and `StatementEvent` name their variants without the aggregate's prefix
  (`TransferEvent::Requested`), their tags unchanged (`#[message(tag = "TransferRequested")]`).
- **The prover reports what it cannot follow instead of dying**: a solver that refuses its timeout, a run lost
  to a proof run within a path, a model that gives a variable no value, or a path with 2^32 terms of a sort end
  the exploration as incomplete or the path as unsupported. `PROVE_TRACE` is gone: the library prints nothing.
- **One gate**: `cargo xtask gates [fast|full]` runs every check the repository holds a change to, and
  `cargo xtask pre-commit` refuses a commit whose tree did not pass the full tier; CI runs the same command. Every
  public item is documented, and the workspace's lints refuse `unwrap`, `expect`, `todo!` and printing outside
  tests. Every Rust block of the README and the guides runs as a doctest; a guide's claim names the test that
  pins it (a test, or a `compile_fail` doctest), and the gate checks it ran; every case of every upstream test
  file in scope (`conformance/upstream.toml`: the domain package's tests and those of what imports it, at the pinned
  commit) passes on the wasm runtime, is traced to the Rust tests that pin it or to a phrase of one of the three
  lists of what is not ported (planned, not applicable to a Rust test library, Rust idioms: the gate counts the
  cases each holds) (`conformance/traced/`, one table per upstream file), or is in a file not ported whole; failure texts
  are pinned whole, those of several lines in files (`UPDATE_SNAPSHOTS=1` rewrites them). See CONTRIBUTING.md. The
  planned cases are counted by the step of the plan that ports them, the section of `docs/not-ported-planned.md`
  their phrase is in. A file the reader of upstream's tests cannot read is traced case by case, or stays not ported whole (`unread`).
- **The todo service's reference model is the example's**: `todo_service::todo_model()` is the event-sourced todo
  list a `Verify::driver` run checks the service against.
- **One report, one error**: `Verify` returns one `Report` whether it checked a model or a driver, read through
  methods; a host's calls fail with one `HostError<R>`, the rejection `R` typed. The proof types need `prove`.
- Apache-2.0. MSRV 1.91. Features: `derive` (on by default; the derive crate depends on syn 3), `prove` (the
  prover, with z3) and `wasm` (the JavaScript binding); the prover and the binding were crates of their own.

### Differences from upstream

See [docs/differences-from-upstream.md](docs/differences-from-upstream.md).
