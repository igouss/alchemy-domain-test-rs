Up: [README.md](../README.md)

## Stories

A story is given/when/then over the real model, in memory. Policies, sagas and views run for real. <!-- test: tests/stories/story/steps.rs::decides_evolves_replies_and_projects --> <!-- test: tests/stories/story/steps.rs::routes_one_event_to_two_keys_each_with_its_own_handlers --> <!-- test: tests/runs/saga_compensations/transfers.rs::a_policy_starts_a_saga_that_debits_and_credits -->
It fails on any event, rejection, external call or saga defect it does not account for, so a passing story
has accounted for every outcome. <!-- test: tests/stories/story/reports.rs::fails_on_a_committed_event_no_step_asserts --> <!-- test: tests/stories/story/steps.rs::fails_on_an_unasserted_rejection --> <!-- test: tests/stories/story/calls.rs::fails_on_an_unanswered_external_system_call --> <!-- test: tests/stories/orders/defects.rs::a_saga_that_dies_must_be_asserted --> A story is a function; with `#[test]` above it, a test:

```rust
# use alchemy_domain_test::model::DefinitionError;
# use alchemy_domain_test::prelude::*;
# use bank_domain::{Account, AccountEvent, Balance, CurrentActor, DepositMoney, DepositRejection, bank};
#[story]
fn deposits_and_replies_with_the_balance() -> Result<(), DefinitionError> {
    let account = Account::at("a-1");
    Story::new()
        .given(&account, [
            AccountEvent::AccountOpened { customer_id: "sam", owner: "sam", tax_id: "tax-sam" },
            AccountEvent::MoneyDeposited { amount: 50, balance_after: 50 },
        ])
        .provide(CurrentActor::Customer("sam"))   // who sends what follows: without it, `.when` does not compile
        .when(DepositMoney { account_id: "a-1", amount: 100 })
        .then(&account, [AccountEvent::MoneyDeposited { amount: 100, balance_after: 150 }])
        .replied(Balance { balance: 150 })
        .when(DepositMoney { account_id: "a-1", amount: 20_000 })
        .rejected(DepositRejection::TooLarge { max: 10_000 })
        .check_on(&InMemory::new(bank()?));
    Ok(())
}
# fn main() -> Result<(), DefinitionError> {
#     deposits_and_replies_with_the_balance()
# }
```

A story carries what it was provided last, and its type says so (`Story<BlackBox, (), CurrentActor>`): a step that
sends, asks, reads or starts what declares a request context the story does not carry is a compile error, each such
step takes what it declares from what the story carries (a saga's run is started with that alone), and a step group
that provides says it in its return type (see `provide` and `with` in [the steps](story-steps-orders-and-reports.md)). <!-- test: src/story/typed/environment.rs - story::typed::environment::Story<R,L,X>::provide (compile fail) --> <!-- test: tests/stories/story/carriers.rs::a_saga_is_started_with_the_part_it_declares_of_what_the_story_carries -->

### Bare literals: `#[story]`

Under `#[story]` a story writes its literals bare, as upstream's do. <!-- test: tests/stories/literals/rules.rs::fields_nested_values_variants_and_constructors --> A literal in a struct literal's field or
in a constructor's argument (`Some("sam")`, `CurrentActor::Customer("sam")`), or in an array, tuple or `vec![..]`
there, becomes the type that place declares, through `IntLiteral`, `StrLiteral` or `FloatLiteral`: an `Int` takes
any `i64`, a `Str`, a `String` or a `Redacted<Str>` a string, an integer type an integer, a `Timestamp` its
RFC 3339 text or a date (`"2026-01-02T09:00:00Z"`, as its `Debug` prints it; text that is no time panics, naming it), and so do a `Defect` (its message, as in `SagaStatus::Died("the line dropped")`), a block's
`Name` and a recorded span's `AttributeValue`. <!-- test: tests/stories/literals/rules.rs::every_kind_of_field --> <!-- test: tests/stories/literals/rules.rs::constructors_anywhere_and_function_arguments_left_alone --> <!-- test: tests/stories/literals/rules.rs::a_str_and_a_time_from_its_rfc_3339_text_or_a_date --> <!-- test: src/time.rs::tests::a_literal_that_is_not_a_time_panics_naming_it --> <!-- test: tests/runs/saga_runs.rs::a_died_run_carries_its_defect --> <!-- test: tests/bank/views.rs::a_view_lists_each_source_once_and_is_registered_once --> <!-- test: tests/platform/telemetry/projections.rs::a_projection_batch_links_to_the_commits_it_handles --> An array there is written as the collection its place declares,
through `ArrayLiteral`: an array, or a `Vec` (`Page { entries: [..], cursor: None }`), as `Debug` prints one; an
array behind a `&` or in a `vec![..]` stays one. <!-- test: tests/stories/literals/rules.rs::every_kind_of_field --> <!-- test: tests/stories/literals/todo.rs::a_page_a_story_expects_pastes_back --> <!-- test: tests/stories/literals/rules.rs::an_array_behind_a_reference_or_in_a_vec_stays_an_array --> Function and method arguments (`Account::at("a-1")`), patterns, consts and suffixed literals (`5_u8`) are left as written, and a literal
its place cannot take is an error on the literal (``a string literal cannot be a `Int` ``). <!-- test: tests/stories/literals/rules.rs::constructors_anywhere_and_function_arguments_left_alone --> <!-- test: tests/stories/literals/rules.rs::patterns_are_left_as_written --> <!-- test: tests/stories/literals/rules.rs::const_contexts_are_left_as_written --> <!-- test: tests/stories/literals/rules.rs::a_suffixed_literal_keeps_the_type_its_suffix_says --> `#[story]` only
rewrites, so a test is `#[test] #[story]`; it also goes on a helper, an impl, an inline module or a doc test's `main`. <!-- test: tests/stories/literals/placements.rs::a_helper_and_an_impl --> <!-- test: tests/stories/literals/placements.rs::inline::in_an_inline_module --> <!-- test: tests/stories/literals/placements.rs::story_before_test -->
Every story in this guide is written so; its snippets leave out the attributed fn around their steps.

### A printed story pastes and runs

A story `Verify` prints (over a model or a driver), the story of a prover's counterexample, and a story's own
`Display` (a `Story` or a `DynStory` written back as its steps) are story code: pasted into a `#[test] #[story]`
fn with the driver added (`.check_on(&model)`, and a `let` for a stream's `Ref` if you like), they compile and
run. <!-- test: tests/stories/specs/reports.rs::a_story_written_back_pastes_and_fails_the_same_way --> <!-- test: tests/platform/dynamic/stories.rs::the_clock_only_moves_forward_by_a_duration --> <!-- test: tests/stories/orders/verifying.rs::verify_finds_the_sequence_that_breaks_a_rule --> <!-- test: tests/verification/todo/conformance.rs::the_shortest_divergence_from_the_model_is_a_story_of_what_the_model_answers --> <!-- test: prove/tests/rules/clock.rs::a_counterexample_whose_values_hold_a_time_pastes_into_a_story --> Each value is its `Debug` text, which `#[story]` reads as written; a dynamic story's is a `Val::new(..)` of
it. <!-- test: tests/stories/specs/reports.rs::a_story_writes_itself_back_as_its_steps --> <!-- test: tests/stories/specs/reports.rs::a_story_written_back_pastes_and_fails_the_same_way --> What only code can say is a comment: the state a prover's counterexample starts from (`// from ..`, which a
history has to reach), a death (`// dies: ..`), a check a step's code holds (`/* a check */`), and, in a
story's `Display`, a step that looks inside the model, but for those a story `Verify` prints has. <!-- test: src/story/script.rs::tests::each_step_prints_as_the_code_of_a_story --> <!-- test: src/verify/tests/deaths.rs::a_command_that_dies_is_shown_and_does_not_fail_the_verification_by_default --> <!-- test: tests/stories/specs/reports.rs::a_story_writes_itself_back_as_its_steps --> <!-- test: tests/stories/specs/reports.rs::a_step_verify_prints_is_code_and_one_it_does_not_is_a_comment --> One
printer writes both: a typed story's `.when` (and a `.rejected(..)` after it), `.provide`, `.clock`, a `.then` of
events (`.then_nothing` of none) and an answer (`.succeed::<Op>(..)`, `.fail::<Op>(..)`) are written as `Verify` prints them, so a printed story,
pasted, writes itself back as it printed, line for line. <!-- test: tests/stories/orders/verifying.rs::verify_finds_the_sequence_that_breaks_a_rule --> <!-- test: tests/verification/upstream/verify.rs::a_command_refused_on_the_way_prints_with_its_rejection --> A call is
`.call::<Op>(expected)`, its arguments or a pattern of some of them (upstream's `Story.call(op, partialArgs)`): one
`Verify` prints is written back as it is, <!-- test: tests/stories/orders/verifying.rs::the_story_of_a_sequence_shows_each_event_that_stayed_once --> and a pattern as its `Debug` form. <!-- test: tests/stories/specs/reports.rs::a_step_verify_prints_is_code_and_one_it_does_not_is_a_comment --> A call `call_as` names stays a comment, and so do a `.then`
with `any_order` or `in_order` groups, a `.given`, an answer to a call `call_as` names, and every step of a dynamic
story that looks inside the model. <!-- test: tests/stories/specs/reports.rs::a_step_verify_prints_is_code_and_one_it_does_not_is_a_comment --> The text cannot carry two things. `Debug` writes an enum's
variant without its enum, so the pasted story needs the variants in scope (`use AccountEvent::*`). <!-- test: tests/stories/specs/reports.rs::a_story_written_back_pastes_and_fails_the_same_way --> And
`#[story]` reads a literal in a field or a constructor's argument, not one that is a whole method argument, so an
event, reply or answer that prints as a bare literal of one of this crate's types (an `Int` event's `[-1]`) is
written as that type (`[Int::new(-1)]`). <!-- test: prove/tests/rules/clock.rs::a_rule_broken_at_some_times_only_is_violated_at_a_time_the_printed_story_reproduces --> <!-- test: tests/stories/literals/rules.rs::constructors_anywhere_and_function_arguments_left_alone --> A redacted value prints `<redacted>`, never its value. <!-- test: tests/stories/specs/reports.rs::a_story_never_prints_a_redacted_answer_but_compares_it --> A story `Verify`
prints of a model defined at run time is written as a typed one; its commands are `Val`s, so it is rewritten as a
`DynStory` (`.when(Val::new(..))`, and `.then(&StreamRef::aggregate("Counter", "c-1"), [Val::new(..)])` for a
`.then(&Counter::at("c-1"), [..])`) to run. <!-- test: src/verify/tests/dynamic.rs::a_relation_over_one_aggregate_twice_is_given_two_instances --> <!-- test: src/verify/tests/dynamic.rs::a_decide_that_faults_ends_the_story_with_the_command_it_was_deciding --> <!-- test: src/verify/tests/dynamic.rs::a_story_verify_prints_of_a_model_defined_at_run_time_runs_as_a_dyn_story --> The story `Verify` prints provides the request contexts each command
was sent with before it, as one value (`.provide(..)`: one alone, or their tuple), where the story does not carry
them so already, and no value no step is sent with. <!-- test: tests/stories/story/services.rs::verify_tries_each_value_of_a_context_and_its_story_provides_each --> <!-- test: src/verify/tests/driver_contexts.rs::the_first_value_of_each_context_is_provided_as_one_value_when_the_story_starts --> <!-- test: tests/stories/story/carriers.rs::verify_provides_a_command_its_two_contexts_as_one_value --> <!-- test: src/verify/tests/driver_contexts.rs::an_act_whose_command_declares_two_contexts_is_provided_both_as_one_value -->

`evolve` gets each event's `Envelope`: its instance, stream, number on the stream, commit time (`at()`),
command id and correlation id (the flow it belongs to: see "Telemetry"), as upstream's does, for state kept by commit time (a daily limit, say). <!-- test: tests/runs/commit_time.rs::evolve_keeps_state_by_the_commit_time --> <!-- test: tests/runs/commit_time.rs::evolve_sees_the_command_and_the_flow_its_event_was_committed_in --> In a proof the commit time
and `decide`'s `cx.now()` are one time per command, any time, so code that reads the clock is proved for every
time (see [Proving an aggregate's rules](proving-rules.md)). <!-- test: prove/tests/rules/clock.rs::a_rule_over_code_that_reads_the_clock_is_proved_for_every_time -->

`decide` gets a `Cx` besides the state and the command (upstream's `DecideContext`): the clock (`cx.now()`), the
id the command was sent under (`cx.command_id()`, which its events' envelopes carry too), for an aggregate's
command its instance's version before it (`cx.version()`: a decision reads each instance's from its slot),
the request context the command declares (`cx.context()`) and the decide span (`cx.annotate`). <!-- test: tests/bank/accounts.rs::the_daily_limit_uses_the_story_clock --> <!-- test: tests/runs/command_ids.rs::decide_sees_the_id_a_command_is_sent_under_and_its_instances_version --> <!-- test: tests/runs/envelopes.rs::a_trigger_and_a_fold_carry_the_command_and_the_flow_of_their_event --> <!-- test: tests/verification/decisions/instances.rs::a_slot_is_read_at_its_version_and_replies_at_the_version_after --> <!-- test: tests/stories/story/services.rs::decide_reads_the_context_its_commands_middleware_provides --> <!-- test: tests/platform/telemetry/flows.rs::records_only_what_a_handler_annotates_on_the_engines_span --> In a proof the id
and the version are any, and so is the request context. <!-- test: prove/tests/lock/reads.rs::a_rule_over_the_events_is_locked_with_what_decide_records --> <!-- test: prove/tests/lock/reads.rs::a_rule_over_the_command_and_its_sender_is_locked_with_what_it_reads -->

`rejected` and `replied` type-check against the last `when`: they take only that command's `Rejection` and `Reply`.

A step names a block as upstream's does, by its value: a view, a stream, a query, a saga, a signal and a
compaction are unit types (`.view(AccountSummary, "a-1", ..)`, `.saga(ExecuteTransfer, "t-1", ..)`). An
external operation's type is its input, so the steps about calls name it as a type (`.succeed::<Score>(..)`). A
query's input, a saga's input and a signal's value are anything that converts into them (`.query(TodoById, "t-1",
..)`). Every other call that names a block names it the same way (see "Conventions").

A story's steps, the orders of concurrent work it runs, and what it reports are in [Steps, orders and reports](story-steps-orders-and-reports.md).
