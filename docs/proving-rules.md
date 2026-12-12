Up: [README.md](../README.md)

## Proving an aggregate's rules


A search checks the sequences it runs. A proof covers every state the invariants allow and every input. Domain
types that are to be proved hold `Int` and `Str` in place of `i64` and `String`. These are this crate's own
values: concrete in stories and production, and symbolic only while a prover runs the real `decide`, `evolve` and
rules. The prover is the `alchemy-domain-prove` crate, which needs z3. The state, the commands and the request
contexts implement `Symbolic`, with `#[derive(Symbolic)]` (feature `derive`). The example bank derives it on its
aggregates' states and commands and on its request context, and `prove/tests/` proves its `Account` and its
`ContactDetails`, whose address is a `Sealed<Str>` (`Sealed<T>` is `Symbolic` when `T` is; prove/README.md shows
the derive). <!-- test: prove/tests/verify/account.rs::the_account_is_proved_in_the_search --> <!-- test: prove/tests/verify/contact.rs::the_contact_details_are_proved_in_the_search --> `Verify` proves the rules it checks with a prover:

```rust
# use alchemy_domain_test::prelude::*;
# use bank_domain::*;
# #[story]
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let lock = std::env::temp_dir().join(format!("rules-md-{}.lock", std::process::id()));
use alchemy_domain_prove::Prove;
use alchemy_domain_test::verify::RuleId;

Verify::new(&InMemory::new(Model::builder("Accounts").aggregate(Account).build()?))
    .commands([
        act(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }),
        act(DepositMoney { account_id: "a-1", amount: 700 }),
        act(WithdrawMoney { account_id: "a-1", amount: 400 }),
    ])
    .provide(CurrentActor::Customer("sam"))
    .prove(Prove::new(Account))                         // every command Account lists, with any value of each context it declares
    .require_proved([RuleId::new("Account", "NeverOverdrawn")])   // reads Account.NeverOverdrawn
    .lock(&lock)                                        // a file kept with the tests: see `lock(file)` below
    .check();
# std::fs::remove_file(&lock)?;
# Ok(())
# }
```

A proof decides every command the aggregate lists in its `type Commands`, as upstream's proves the commands an
aggregate declares: `Prove::new(A)` compiles only when each of them is `Symbolic`, so none can be left out. <!-- test: prove/tests/verify/proved.rs::a_command_the_aggregate_does_not_list_is_decided_by_nothing --> <!-- test: prove/tests/verify/proved.rs::a_listed_command_nothing_sends_is_proved_against -->

Each proof starts from a state its type allows (`Symbolic::allowed`: each `range` field in its range, each
`default` field at its default, each `Timestamp` in years 0000 to 9999), so it follows from the one before only
where every command leaves such a state. <!-- test: prove/tests/derive.rs::a_value_is_allowed_when_each_field_is_one_fresh_makes --> <!-- test: src/time.rs::tests::a_time_is_allowed_from_year_0000_to_9999 --> <!-- test: prove/tests/upstream/guards.rs::a_command_that_takes_the_state_out_of_its_range_is_not_proved --> The prover proves that of each command too ("the state stays one its
type allows", `Proof::fits`), as upstream's proves each command keeps the state's schema. <!-- test: prove/tests/upstream/guards.rs::a_command_that_takes_the_state_out_of_its_range_is_not_proved --> While a command may
leave one, or the initial state is not one, no rule of the aggregate is proved (`Unproved::Leaves`,
`Unproved::StartsOutside`): "not proved: proved only from a state its type allows, which Lower leaves: ..". <!-- test: prove/tests/rules/ranges.rs::an_initial_state_out_of_its_range_proves_nothing -->

A `Timestamp` holds an `Int` of milliseconds, so time is symbolic too. <!-- test: prove/tests/rules/clock.rs::a_rule_over_code_that_reads_the_clock_is_proved_for_every_time --> In a proof the clock (`cx.now()`, and
each event's `envelope.at()`) is one fresh time per command, any from 1970 to 2100, as upstream's prover takes
it, and a time a state or command holds is any time `Timestamp::parse` reads (years 0000 to 9999). <!-- test: prove/tests/lock/reads.rs::a_rule_over_the_events_is_locked_with_what_decide_records --> <!-- test: prove/tests/rules/clock.rs::a_rule_over_code_that_reads_the_clock_is_proved_for_every_time --> <!-- test: prove/tests/upstream/time.rs::times_are_compared_and_moved_and_the_clock_in_decide_is_the_commands_time --> Compare times,
and add `Duration`s to them or subtract them; `millis()`, `to_iso()` and formatting read a known time only, and a proof reports
them as not followed. <!-- test: prove/tests/upstream/time.rs::times_are_compared_and_moved_and_the_clock_in_decide_is_the_commands_time --> <!-- test: prove/tests/rules/clock.rs::the_clock_read_out_as_milliseconds_is_not_followed --> <!-- test: prove/tests/rules/readouts.rs::the_clock_read_out_as_text_is_not_followed --> A counterexample shows the time it ran at, and its story steps start with that
`.clock(..)`. <!-- test: prove/tests/rules/clock.rs::a_rule_broken_at_some_times_only_is_violated_at_a_time_the_printed_story_reproduces --> <!-- test: prove/tests/rules/clock.rs::a_counterexample_whose_values_hold_a_time_pastes_into_a_story -->

- A rule the prover proves against every command, and that holds on the initial state, is `Standing::Proved`
  when every command also leaves a state its type allows and the initial state is one (above). <!-- test: prove/tests/verify/proved.rs::a_rule_proved_for_every_command_is_proved --> <!-- test: prove/tests/rules/ranges.rs::an_initial_state_that_breaks_a_rule_every_command_keeps_proves_it_nothing --> <!-- test: prove/tests/upstream/guards.rs::a_rule_only_proved_from_a_state_in_range_is_checked --> <!-- test: prove/tests/rules/ranges.rs::an_initial_state_out_of_its_range_proves_nothing --> It
  is still searched. <!-- test: prove/tests/verify/proved.rs::a_rule_proved_for_every_command_is_proved --> Otherwise it stands as the search leaves it, `Checked` or `Broken`, and `Rule::unproved`
  says why: the command and the verdict (`Violated` with the state, `NotTranslated` with the domain's line when
  it is known, `Bounded`, `Unknown`, `Misread`, `Unconfirmed`). <!-- test: prove/tests/verify/unreached.rs::a_rule_broken_only_from_unreached_states_is_checked_with_the_counterexample --> <!-- test: prove/tests/verify/account.rs::a_rule_is_broken_by_the_command_its_proof_found --> <!-- test: prove/tests/verify/not_proved.rs::why_a_rule_is_not_proved_names_the_command --> <!-- test: src/verify/tests/prover.rs::a_rule_the_prover_does_not_decide_is_checked_and_says_why --> <!-- test: prove/tests/rules/not_followed.rs::what_cannot_be_followed_is_reported --> <!-- test: prove/tests/rules/verdicts.rs::a_rule_over_a_vec_is_bounded --> <!-- test: prove/tests/rules/confirmed.rs::a_broken_rule_the_real_code_does_not_confirm_is_unconfirmed -->
- A rule broken only from a state no sequence reaches is reported as upstream reports it: "not proved: C breaks
  it from S, a state the rules allow ... If none can, say so in an invariant". <!-- test: prove/tests/verify/unreached.rs::a_rule_broken_only_from_unreached_states_is_checked_with_the_counterexample --> <!-- test: prove/tests/upstream/verify.rs::a_rule_true_and_not_proved_says_which_state_the_proof_started_from --> The counterexample follows as
  story steps, the counterexample's `.clock(..)` first (their values are `Debug` forms, as above). <!-- test: prove/tests/verify/unreached.rs::a_rule_broken_only_from_unreached_states_is_checked_with_the_counterexample --> Each command a
  proof breaks a rule with is added to the commands the search sends, at the counterexample's time
  (`act(c).at(now)`): the search moves its clock there first, a `.clock(..)` step of the story. <!-- test: prove/tests/rules/clock.rs::verify_sends_a_counterexample_at_its_time_and_breaks_a_rule_broken_at_later_times_only --> <!-- test: prove/tests/verify/account.rs::a_rule_is_broken_by_the_command_its_proof_found --> From a state a
  sequence reaches, the failure is then an ordinary broken rule with its story. <!-- test: prove/tests/verify/account.rs::a_rule_is_broken_by_the_command_its_proof_found --> The search's clock starts at
  2026-01-01 and only moves forward, so a counterexample at an earlier time is sent at the search's time: a rule
  broken only at such times stays not proved, with that wording and the counterexample's `.clock(..)`, even
  from a state a sequence reaches. <!-- test: prove/tests/rules/clock.rs::verify_leaves_a_rule_broken_at_some_times_only_unproved_with_the_clock_it_breaks_at -->
- A rule is not proved when the proof does not cover the model as `Verify` ran it. <!-- test: src/verify/tests/prover.rs::a_command_a_prover_leaves_out_keeps_the_rule_unproved_and_is_named --> <!-- test: prove/tests/verify/not_proved.rs::a_decision_that_reads_the_aggregate_keeps_a_rule_checked --> The report says which gap
  (`Gap`):
  - a command the aggregate lists that the proof leaves out: it has no `CommandProof` of it, or no `Row` of it in
    the rule (`Gap::Command`, "Withdraw is a command of Ledger that the proof does not cover: its prover left it
    out"). <!-- test: src/verify/tests/prover.rs::a_command_a_prover_leaves_out_keeps_the_rule_unproved_and_is_named --> Commands are matched by type (`CommandProof::id`, `Row::id`), not by name. <!-- test: src/verify/tests/prover.rs::a_command_a_prover_leaves_out_keeps_the_rule_unproved_and_is_named --> `Prove<A>` decides every
    command `A::Commands` lists, so only a `Prover` of your own can leave one out; a command of a model defined
    at run time has no type, and no proof covers it. <!-- test: prove/tests/verify/proved.rs::a_command_the_aggregate_does_not_list_is_decided_by_nothing --> <!-- test: src/verify/tests/prover.rs::a_command_a_prover_leaves_out_keeps_the_rule_unproved_and_is_named --> <!-- test: src/verify/tests/dynamic.rs::a_command_of_a_model_defined_at_run_time_is_covered_by_no_proof --> The model sends a command the aggregate does not list to
    nothing (`nothing in the model Bank decides C`). <!-- test: prove/tests/verify/proved.rs::a_command_the_aggregate_does_not_list_is_decided_by_nothing -->
  - a decision of the model that reads the aggregate, and so may record on it (proving decisions is not
    ported: see "What is not ported") <!-- test: prove/tests/verify/not_proved.rs::a_decision_that_reads_the_aggregate_keeps_a_rule_checked -->
- `require_proved([..])` fails the verification for each named rule that is only checked, not looked at, or
  missing. <!-- test: prove/tests/verify/proved.rs::without_a_prover_a_required_rule_is_only_checked --> <!-- test: prove/tests/verify/proved.rs::a_required_rule_no_sequence_looks_at_fails_as_not_looked_at --> A command that no state the invariants allow lets record an event (`accepted == Some(false)`) fails
  it too. <!-- test: prove/tests/verify/not_proved.rs::a_command_never_accepted_fails_the_verification -->
- A command a proof finds dying (overflowing, say) from a state the invariants allow, on inputs the real code
  confirms, is shown with its counterexample as story steps (`! Account.DepositMoney dies: ..`). <!-- test: src/verify/tests/deaths.rs::a_command_that_dies_is_shown_and_does_not_fail_the_verification_by_default --> <!-- test: prove/tests/verify/account.rs::the_account_is_proved_in_the_search --> <!-- test: prove/tests/rules/confirmed.rs::a_death_the_real_code_does_not_confirm_is_not_a_death --> By default
  (`Deaths::Shown`) that alone does not fail the verification, as upstream's `Verify` takes a handler that dies
  as keeping every rule. <!-- test: src/verify/tests/deaths.rs::a_command_that_dies_is_shown_and_does_not_fail_the_verification_by_default --> `.deaths(Deaths::Fail)` makes each fail it, as a death fails `Proof::proved` and
  upstream's `Prove`. <!-- test: src/verify/tests/deaths.rs::a_command_that_dies_fails_the_verification_when_deaths_fail_it --> A death a sequence the search runs reaches is another thing, and always fails the
  verification, whichever the setting (upstream's `Verify` finds the real code failing on a sequence, and is not
  verified): a panic of the model's code (an overflow, a `panic!`, a rule that panics) ends that sequence, and
  "the model's code never dies" is broken, with the panic's message and the shortest sequence found as the story,
  ending in `.when(C)  // dies: <message>` when it died deciding `C`, or in a `// dies: <message>` line when it
  died after (a policy, a saga, a view, a rule). <!-- test: src/verify/tests/deaths.rs::a_death_a_sequence_reaches_fails_the_verification_with_the_shortest_story_to_it --> <!-- test: src/verify/tests/deaths.rs::a_death_after_a_command_is_sent_ends_the_story_after_it --> The search catches the panic (`catch_unwind` around the one
  sequence, whose runtime is its own and dropped with it) and stops there; the panic hook is left as it is, so the
  panic's message and line show in the test's captured output. <!-- test: src/verify/tests/deaths.rs::a_death_after_a_command_is_sent_ends_the_story_after_it --> Catching needs unwinding, the default of the test profile: under `panic = "abort"` a panic ends the
  process, as it does a story.
- `lock(file)` keeps each rule in a file, as it is written (`rule!` keeps its text), as upstream keeps it:
  - An aggregate's invariant or transition a prover reads is kept as what it means too: solver formulas, one per
    shape of the state. <!-- test: prove/tests/lock/main.rs::a_new_lock_keeps_each_rule_as_what_it_means --> <!-- test: prove/tests/lock/shapes.rs::an_invariant_over_an_enum_state_is_locked_once_per_variant -->
  - A rule changed so that the rules now allow a state the locked one refused fails, with that state. <!-- test: prove/tests/lock/main.rs::a_weaker_rule_fails_with_a_state_it_lets_through -->
  - A rewrite that says as much or more is kept. <!-- test: prove/tests/lock/main.rs::a_rewrite_that_means_the_same_or_more_passes -->
  - A rule taken out fails. <!-- test: prove/tests/lock/main.rs::a_rule_taken_out_fails -->
  - A rule no prover reads (a model's own, a decision's, an aggregate's without a prover) whose text changed, but
    for what a formatter changes (spaces, a comma before a closing bracket), fails (`Counting.NoNegativeCount
    changed from the rule locked in verify.lock: only an invariant or a transition of an aggregate is compared with
    the one it was`; for an aggregate's, `Gauge.NonNegative changed from the rule locked in rewritten.lock, and only
    its text is locked, as no prover reads it: give Verify the aggregate's prover to compare it`). <!-- test: src/verify/tests/model_lock.rs::a_model_rule_is_locked_as_it_is_written --> <!-- test: src/verify/tests/model_lock.rs::a_model_rule_whose_text_changed_fails_against_its_lock --> <!-- test: src/verify/tests/model_lock.rs::a_model_rule_a_formatter_changed_holds_against_its_lock --> <!-- test: tests/verification/decisions/verifying.rs::a_decisions_rule_is_locked_as_it_is_written --> <!-- test: prove/tests/lock/reads.rs::a_rule_kept_as_written_whose_text_changed_fails -->
  - A rule no prover reads is kept as it is written only, and gains its meaning when a prover reads it. <!-- test: prove/tests/lock/reads.rs::a_rule_no_prover_reads_is_kept_as_written --> So is a
    rule the prover cannot read (a symbolic value formatted, say, or the events of a command the aggregate does not
    list), and the report lists it under "Locked as written only". <!-- test: prove/tests/lock/reads.rs::a_rule_over_the_events_of_an_aggregate_that_lists_no_commands_is_locked_as_written --> <!-- test: src/verify/tests/prover.rs::a_rule_the_prover_cannot_read_is_locked_as_written_and_says_so --> A rule over `step.events()` is read over what `decide` records for the command. <!-- test: prove/tests/lock/reads.rs::a_rule_over_the_events_is_locked_with_what_decide_records -->
  - `LockMode::Update` (what `UPDATE_VERIFY_LOCK=1` selects) locks every rule as it is and reports what was let go. <!-- test: prove/tests/lock/main.rs::update_relocks_on_purpose --> Under `CI` nothing is written,
    and a rule the file lacks fails. <!-- test: prove/tests/lock/main.rs::under_ci_nothing_is_written_and_a_rule_not_locked_fails --> `lock_mode(LockMode::..)` sets the mode, and the environment (`CI`, `UPDATE_VERIFY_LOCK`) is read only when it is not set. <!-- test: prove/tests/lock/main.rs::update_relocks_on_purpose --> <!-- test: src/verify/tests/lock_mode.rs::ci_wins_then_update_lock_then_check -->
- Without `prove`, `Verify` behaves as it does without a prover: every rule is at best `Checked`. <!-- test: src/verify/tests/prover.rs::without_a_prover_nothing_is_proved -->

What a proof assumes, what it cannot do, and how it compares with upstream's is in
[`prove/README.md`](../prove/README.md).

