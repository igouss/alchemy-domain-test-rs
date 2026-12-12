Up: [README.md](../README.md)

## Models defined at run time

`alchemy_domain_test::dynamic` is the supported way to define a model while the program runs: from another
language's blocks (the wasm binding hosts JavaScript models with it, see [`wasm/README.md`](../wasm/README.md)), from
a configuration, or from a generator. It is part of the crate, not behind a feature, because it is not a second
engine: the runtime, the story runner and `Verify` run on it, and every typed block above lowers into its spec
(`Aggregate` into an `AggregateSpec`, a view into a `ViewSpec`, ...; `ModelBuilder` wraps a `ModelSpec`). A
model built here is checked by the same `build`, and its stories run and fail with the same texts. <!-- test: tests/platform/dynamic/checks.rs::a_policy_that_reacts_to_an_event_no_source_emits_is_refused --> <!-- test: tests/platform/dynamic/twins.rs::a_story_by_name_fails_as_its_typed_twin_does -->

Values are `Val`s (any `Message`, erased), blocks are named by `Name`s, instances are `StreamRef`s, and a host
callback returns `Result<_, Fault>`: a `Fault` halts the run (`Halt::Faulted`), where a typed model could only
panic. <!-- test: tests/platform/dynamic/stories.rs::a_host_callback_that_faults_halts_the_run --> A story is a `DynStory` of the same steps, named by name:

```rust
use alchemy_domain_test::dynamic::{
    AggregateSpec, Check, CommandSpec, DynStory, Fault, ModelSpec, StreamRef, Val,
};
use alchemy_domain_test::driver::InMemory;
use alchemy_domain_test::message::{Exit, Message};
# use alchemy_domain_test::story::story;
# #[story]
# fn main() {

/// The values the host hands over. A binding wraps its language's values;
/// here one enum stands in for them, tagged by its variant.
#[derive(Clone, Debug, PartialEq, Message)]
enum Value {
    Deposit { account: String, amount: i64 },
    Deposited { amount: i64 },
    Balance { balance: i64 },
    TooLarge,
}

fn value(val: &Val) -> Result<&Value, Fault> {
    val.downcast_ref::<Value>().ok_or_else(|| Fault::new("not a Value"))
}

let deposit = CommandSpec::new(
    "Deposit",
    // The instance it is for.
    |command: &Val| match value(command)? {
        Value::Deposit { account, .. } => Ok(account.clone()),
        other => Err(Fault::new(format!("{other:?} is not a Deposit"))),
    },
    // Its events, or its rejection.
    |_: &Val, command: &Val, _: &_| match value(command)? {
        Value::Deposit { amount, .. } if *amount > 10_000 => Ok(Exit::Failure(Val::new(Value::TooLarge))),
        Value::Deposit { amount, .. } => Ok(Exit::Success(vec![Val::new(Value::Deposited { amount: *amount })])),
        other => Err(Fault::new(format!("{other:?} is not a Deposit"))),
    },
    // Its reply, from the state after it and its events.
    |state: &Val, _: &[Val], _: &Val| Ok(state.clone()),
);
let bank = ModelSpec::new("Bank")
    .aggregate(
        AggregateSpec::new(
            "Account",
            Val::new(Value::Balance { balance: 0 }),
            |state: &mut Val, event: &Val, _: &_| {
                let Value::Deposited { amount } = value(event)? else {
                    return Err(Fault::new("not an event of Account"));
                };
                let amount = *amount;
                match state.make_mut::<Value>() {
                    Some(Value::Balance { balance }) => *balance += amount,
                    _ => return Err(Fault::new("not the state of Account")),
                }
                Ok(())
            },
        )
        .events(["Deposited"])
        .command(deposit),
    )
    .build()
    .expect("the bank is well defined");

let account = StreamRef::aggregate("Account", "a-1");
let deposit = |amount| Val::new(Value::Deposit { account: "a-1", amount });
DynStory::new()
    .when(deposit(100))
    .then(&account, [Val::new(Value::Deposited { amount: 100 })])
    .replied(Val::new(Value::Balance { balance: 100 }))
    .when(deposit(20_000))
    .rejected(Val::new(Value::TooLarge))
    .state(&account, Check::equals(Val::new(Value::Balance { balance: 100 })))
    .outcome_on(&InMemory::new(bank))
    .expect("the story passes");
# }
```

- Policies, sagas, queries, projections and compactions are given as factories (`PolicySpec::new(name, |r| ..)`),
  built afresh per run as typed ones are (a saga that traces and counts its own runs says so with
  `SagaSpec::observes_runs`; see "Spans the runtime does not open"). <!-- test: tests/platform/dynamic/runs.rs::whether_a_projection_follows_a_rewrite_is_up_to_the_handler_each_run_builds --> <!-- test: tests/platform/dynamic/runs.rs::a_paged_query_takes_the_page_sizes_each_run_builds_it_with --> <!-- test: tests/platform/dynamic/runs.rs::a_policy_and_a_saga_are_built_once_for_each_run --> <!-- test: tests/platform/telemetry/observing.rs::a_saga_that_observes_its_runs_is_told_its_cause_and_the_runtime_records_no_run --> A policy or a saga acts through `Effects`' by-name methods
  (`send_val`, `send_val_as`, `call_op`, `wait_signal`, `hold`, `defect`): the typed methods' erased forms, with `in_span` and
  `run_cause` for a host that traces its handlers itself (see "Spans the runtime does not open").
- `InMemory` has what only a host needs: `stub_operation` and `adapt_operation` by `OperationRef` (an
  `OperationAdapter`: `OperationAdapter::new(adapter)`, or `OperationAdapter::observing(adapter)` for one that
  traces its own calls, see "Spans the runtime does not open"; `HostBuilder::adapt_operation` on a host), and a story has
  `dialect`, which changes how a report writes the model's values and names steps (a `Dialect` gives `show` and `brief` of a `Val`, `list`,
  `group`, `ended` and `term`s, and `reused`, the language's form of a reused command id's `CommandIdReused`, which a
  `rejected` step compares; the default is `RustDialect`). <!-- test: tests/stories/failures/reports.rs::a_dialect_writes_the_report --> <!-- test: tests/platform/dynamic/stories.rs::a_rejected_step_compares_a_reused_command_id_in_the_dialects_form -->
- Time moves by `ClockAt` and `Advance`, which also carry what a host could not parse (`ClockAt::Invalid`,
  `Advance::Back`, `Advance::Invalid`): such a step fails as upstream's does. <!-- test: tests/platform/dynamic/stories.rs::a_clock_step_at_what_is_not_a_time_fails --> <!-- test: tests/platform/dynamic/stories.rs::the_clock_only_moves_forward_by_a_duration --> A typed story's `advance(Duration)` cannot be wrong that way; its `clock` takes the same `ClockAt`, so a text that is not a time fails it too. <!-- test: tests/stories/story/clock.rs::a_clock_step_that_is_not_a_time_fails -->
- A view or a stream that says who reads it is `guarded` with a `ReadGuard`: the request contexts a read is sent
  with (`context(ContextKey::named("Viewer"))`), whether it rejects (`rejects()`), and its validator
  (`validator(|resources| Ok(validate))`), which judges a read from its `ReadRequest`, the key's state (a stream's
  latest entry) and the services. One that declares a context or rejections without a validator is refused with
  `UnvalidatedRead`. <!-- test: tests/platform/dynamic/checks.rs::a_view_or_a_stream_that_guards_its_reads_needs_its_validator --> `Host::view_as_on`, `peek_as_on` and `entries_as_on` and `DynStory`'s `read`, `peek`, `read_none`
  and `peek_none` read as a client, judged. <!-- test: tests/platform/dynamic/hosts.rs::a_view_and_a_stream_by_name_are_read_as_their_validators_judge_the_caller --> <!-- test: tests/platform/dynamic/stories.rs::a_story_reads_a_guarded_view_and_stream_by_name_as_the_reader_provided -->
- A view declares the tags it may emit with `ViewSpec::events`, an aggregate those it may record with
  `AggregateSpec::events`. A view's other emission fails the story (`a policy or projection failed: DefinitionError:
  V emitted 'X', which it does not declare in events`). <!-- test: tests/platform/dynamic/declarations.rs::an_undeclared_event_fails_what_recorded_it_and_commits_nothing --> An aggregate's other event is a `DefinitionError: A does not
  declare event 'X'` of whatever recorded it, and nothing it recorded with it commits: the step (`When`, `Given`,
  `Rewrite` for a replacement, `Compact` for a roll-up) fails with it, and a policy or saga dies with it. <!-- test: tests/platform/dynamic/declarations.rs::an_undeclared_event_fails_what_recorded_it_and_commits_nothing --> A decision
  checks every instance's events before any commits. <!-- test: tests/platform/dynamic/declarations.rs::an_undeclared_event_fails_what_recorded_it_and_commits_nothing --> Upstream's story does not fail the step: the defect escapes
  it, and the whole story dies with the `DefinitionError` (no failure report); see `conformance/RESULTS.md`.
- A command declares what it decides, as upstream's command lists `events` and `rejects`: `CommandSpec::events` and
  `CommandSpec::rejects` (by tag), and `DecisionSpec::events` and `rejects` for a decision's command. `decide`
  answering another is judged before anything commits, and before the aggregate's own `events`: a `DefinitionError:
  Counter.decide.Add returned 'X', which Add does not declare in events` (`... in rejects`) of whatever sent the
  command, reported as an undeclared event is. <!-- test: tests/platform/dynamic/judging.rs::an_undeclared_decision_fails_what_sent_the_command_and_commits_nothing --> A decision's answer that is not an event recorded on an instance it
  read is `ReadsVal::stray`, upstream's `UnreadRecord` (``DefinitionError: Transfer returned Sent, which is not an
  event recorded with a read instance's `record` ``), judged in its place among what it recorded. <!-- test: tests/platform/dynamic/judging.rs::an_undeclared_decision_fails_what_sent_the_command_and_commits_nothing --> A typed command
  cannot answer what it does not declare: its rejections are its `Rejection` type, and its events its aggregate's
  `Event` type (one enum per aggregate, so the subset upstream's `events` names per command is not expressed).
- A `CommandSpec`'s `decide` answers an `Exit`: its events (`Exit::Success`), its rejection (`Exit::Failure`), or its
  death (`Exit::Die`), a defect of whatever sent the command, as upstream's `UnhandledCommand` dies (Kernel.ts): the
  step fails with it, a policy or saga dies with it, and nothing commits. <!-- test: tests/platform/dynamic/stories.rs::a_command_whose_decide_dies_fails_its_step_and_records_nothing --> A `Fault` still halts the run. <!-- test: tests/platform/dynamic/stories.rs::a_host_callback_that_faults_halts_the_run -->
- What a block takes, by tag: `ViewSourceSpec::on` (a view's handlers by tag), `ProjectionSourceSpec::on` and
  `PolicySourceSpec::on` (upstream's `on`); an event of another tag never reaches it, and a policy's or
  projection's tag that none of its sources emits refuses the model (upstream's `NoEmitter`: `Policy P: none of S
  emits 'E'`; an aggregate emits its `events`, a view its `events`, either anything when it declares none). <!-- test: tests/platform/dynamic/checks.rs::a_policy_that_reacts_to_an_event_no_source_emits_is_refused -->
  `RewriteSpec::changes` lists the tags a rewrite's `event` is given (upstream's rewrite `events`, a handler per
  tag); it keeps the others, and reaches a projection only through what it takes of them (a rewrite that deletes
  reaches every consumer of its aggregate); a typed rewrite's `CHANGES` and a typed projection's `ON` lower to
  them. <!-- test: tests/platform/dynamic/checks.rs::a_rewrite_reaches_a_projection_by_the_tags_it_changes_and_the_projection_takes --> <!-- test: tests/stories/tags.rs::a_projection_and_a_rewrite_reach_the_variants_they_name_by_their_tags --> <!-- test: tests/platform/dynamic/checks.rs::a_rewrite_keeps_the_events_it_does_not_change --> `ProjectionHandler::rewriter` gives, per run and source, how the
  handler follows rewrites, or `None`; a reached one that does not refuses the model as the run builds its handlers
  (`Halt::Refused` for a story). <!-- test: tests/platform/dynamic/runs.rs::whether_a_projection_follows_a_rewrite_is_up_to_the_handler_each_run_builds --> A rewrite's `event` may answer a defect (upstream's `InvalidRewrite`, a
  handler that returned nothing): the rewrite fails and nothing changes. <!-- test: tests/platform/dynamic/checks.rs::a_rewrite_whose_handler_dies_changes_nothing --> `QuerySpec::waits_for(Wait)` declares
  what a query waits for, checked against the model. <!-- test: tests/platform/dynamic/checks.rs::a_query_waits_only_for_what_the_model_holds -->

