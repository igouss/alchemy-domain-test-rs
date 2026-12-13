Up: [README.md](../README.md)

## Stories

A story is given / when / then over the real model, in memory: policies, sagas and views run for real. It fails
on any event, rejection, external call or saga death that no step accounts for, so a story that passes has
accounted for every outcome, not only the ones it names. <!-- test: tests/stories/story/reports.rs::fails_on_a_committed_event_no_step_asserts --> <!-- test: tests/stories/story/steps.rs::fails_on_an_unasserted_rejection --> <!-- test: tests/stories/story/calls.rs::fails_on_an_unanswered_external_system_call --> <!-- test: tests/stories/orders/defects.rs::a_saga_that_dies_must_be_asserted --> A story is a value; with `#[test]` over its function, a test:

```rust
# use alchemy_domain_test::DefinitionError;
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

### What the types hold

A story carries the request context it was provided last, in its type (`Story<BlackBox, (), CurrentActor>`). A
step that sends, asks or reads what declares a context the story does not carry is a compile error, so a story
cannot forget who is acting. <!-- test: src/story/typed/environment.rs - story::typed::environment::Story<R,L,X>::provide (compile fail) -->
`rejected` and `replied` take only the last `when`'s rejection and reply types. A group of steps written once
for many stories is a function over a story (`.with(as_sam)`), and says in its return type what it provides.

A story of what a client sees (commands, replies, queries, the clock) runs on any driver: the model in memory,
or an application through its own ports. A step that looks inside the model (history, events, state, views,
calls, sagas) makes it a story only `InMemory` runs, and the compiler says so. See
[Systems that are not event-sourced](systems-that-are-not-event-sourced.md).

### Literals: `#[story]`

Under `#[story]` a story writes its literals bare: a literal in a field or a constructor's
argument becomes the type that place declares (`"sam"` a `Str`, `"2026-01-02T09:00:00Z"` a `Timestamp`).
A number out of its type's range does not compile; a time is read as the step runs, and a text that is no time panics there, naming the text and the line. <!-- test: src/time/timestamp.rs::tests::a_literal_that_is_not_a_time_panics_naming_it --> `#[story]` only rewrites literals, so a test is `#[test] #[story]`. Every snippet in these guides is written so. <!-- test: tests/stories/literals/rules.rs::fields_nested_values_variants_and_constructors -->

### Every order that can matter

When several units of concurrent work are ready at once (policies reacting, saga steps, scheduled commands
falling due) and **conflict**, the story runs once per order, and every run must pass. Two units conflict when
one writes what the other reads or writes; units that do not conflict commute, and one order covers them. <!-- test: tests/stories/orders/ordering.rs::a_story_runs_each_order_of_two_writers_to_one_stream --> <!-- test: tests/runs/conflicts.rs::units_that_only_read_the_same_stream_commute -->
Reads count as well as writes: a command refused in one order and accepted in another is tried both ways. <!-- test: tests/runs/conflicts.rs::a_command_refused_in_one_order_is_accepted_in_another -->
When the model does not order some events, `any_order` and `in_order` group them inside a `then`. A failure in
another order says which unit ran before which. <!-- test: tests/stories/orders/ordering.rs::an_outcome_that_depends_on_the_order_fails_in_the_order_that_changes_it -->

### What a failure prints

The whole story, step by step, with the events so far. Values print as the code that builds them, and a
`Redacted` field prints `<redacted>` but compares by value: <!-- test: tests/stories/story/reports.rs::a_failed_then_reports_every_step_and_the_events_so_far --> <!-- test: tests/stories/failures/reports.rs::a_report_never_prints_a_redacted_value -->

```text
Then: on Account/a-1
  expected [AccountEvent::MoneyWithdrawn { amount: 30, balance_after: 60 }]
  actual   [AccountEvent::MoneyWithdrawn { amount: 30, balance_after: 70 }]

  ✓ 1 Given      Account/a-1: AccountEvent::AccountOpened { customer_id: "sam", owner: "sam", tax_id: <redact…
  ✓ 2 When       WithdrawMoney { account_id: "a-1", amount: 30 }
  ✗ 3 Then       Account/a-1: expected AccountEvent::MoneyWithdrawn { amount: 30, balance_after: 60 }
                              got      AccountEvent::MoneyWithdrawn { amount: 30, balance_after: 70 }
  events so far
    Account/a-1: AccountOpened → MoneyDeposited → MoneyWithdrawn
```

### A printed story pastes and runs

A story `Verify` prints, a prover's counterexample and a story's own `Display` are story code: pasted into a
`#[test] #[story]` fn with the driver added (`.check_on(&model)`), they compile and fail the same way, so a
counterexample becomes a regression test. <!-- test: tests/stories/specs/reports.rs::a_story_written_back_pastes_and_fails_the_same_way --> <!-- test: tests/stories/orders/verifying.rs::verify_finds_the_sequence_that_breaks_a_rule -->
Values are written as the code that builds them, a variant with its enum (`AccountEvent::Withdrew { amount: 30 }`),
so a pasted story needs no variant imported. <!-- test: tests/rules/clock.rs::a_counterexample_whose_values_hold_a_time_pastes_into_a_story -->
A value that is a whole method argument is not rewritten by `#[story]`, so an `Int` event printed `[-1]` is
written `[Int::new(-1)]`. What only code can say (the state a counterexample starts from, a death) is a comment.

A story `Verify` prints of a broken rule ends with `.holds_rule(owner, rule)`, which holds that rule as `Verify`
does, up to the step, so the paste fails on it. One found in an order of reactions or a second delivery a story does
not replay fails earlier, where the story goes another way. <!-- test: tests/stories/rules.rs::a_rule_broken_on_the_way_fails_though_the_end_keeps_it --> <!-- test: tests/verification/upstream/verify.rs::a_broken_rule_fails_with_the_sequence_as_a_story --> <!-- test: tests/verification/upstream/faults.rs::two_reactions_to_one_event_run_in_either_order -->
