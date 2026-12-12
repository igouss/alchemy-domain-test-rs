Up: [README.md](../README.md)

## Stories

A story is given/when/then over the real model, in memory. Policies, sagas and views run for real.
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
        .provide(CurrentActor::Customer("sam"))   // who sends what follows: `DepositMoney` declares it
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

### Bare literals: `#[story]`

Under `#[story]` a story writes its literals bare, as upstream's do. A literal in a struct literal's field or
in a constructor's argument (`Some("sam")`, `CurrentActor::Customer("sam")`), or in an array, tuple or `vec![..]`
there, becomes the type that place declares, through `IntLiteral`, `StrLiteral` or `FloatLiteral`: an `Int` takes
any `i64`, a `Str`, a `String` or a `Redacted<Str>` a string, an integer type an integer, a `Timestamp` its
RFC 3339 text or a date (`"2026-01-02T09:00:00Z"`, as its `Debug` prints it; text that is no time panics at the
literal, naming it), and so do a `Defect` (its message, as in `SagaStatus::Died("the line dropped")`), a block's
`Name` and a recorded span's `AttributeValue`. An array there is written as the collection its place declares,
through `ArrayLiteral`: an array, or a `Vec` (`Page { entries: [..], cursor: None }`), as `Debug` prints one; an
array behind a `&` or in a `vec![..]` stays one. Function and method arguments (`Account::at("a-1")`), patterns, consts and suffixed literals (`5_u8`) are left as written, and a literal
its place cannot take is an error on the literal (``a string literal cannot be a `Int` ``). `#[story]` only
rewrites, so a test is `#[test] #[story]`; it also goes on a helper, an impl, an inline module or a doc test's `main`.
Every story in this guide is written so; its snippets leave out the attributed fn around their steps.

### A printed story pastes and runs

A story `Verify` prints (over a model or a driver), the story of a prover's counterexample, and a story's own
`Display` (a `Story` or a `DynStory` written back as its steps) are story code: pasted into a `#[test] #[story]`
fn with the driver added (`.check_on(&model)`, and a `let` for a stream's `Ref` if you like), they compile and
run. Each value is its `Debug` text, which `#[story]` reads as written; a dynamic story's is a `Val::new(..)` of
it. What only code can say is a comment: the state a prover's counterexample starts from (`// from ..`, which a
history has to reach), a death (`// dies: ..`), a check a step's code holds (`/* a check */`), and, in a
story's `Display`, a step that looks inside the model. The text cannot carry two things. `Debug` writes an enum's
variant without its enum, so the pasted story needs the variants in scope (`use AccountEvent::*`). And
`#[story]` reads a literal in a field or a constructor's argument, not one that is a whole method argument, so an
event, reply or answer that prints as a bare literal of one of this crate's types (an `Int` event's `[-1]`) is
written as that type (`[Int::new(-1)]`). A redacted value prints `<redacted>`, never its value. <!-- test: tests/stories/specs/reports.rs::a_story_never_prints_a_redacted_answer_but_compares_it --> A story `Verify`
prints of a model defined at run time is written as a typed one; its commands are `Val`s, so it is rewritten as a
`DynStory` (`.when(Val::new(..))`) to run. The story `Verify` prints provides the request context each command
was sent with (`.provide(..)`) before it, where it differs from the one provided before. <!-- test: tests/stories/story/services.rs::verify_tries_each_value_of_a_context_and_its_story_provides_each -->

`evolve` gets each event's `Envelope`: its instance, stream, number on the stream, commit time (`at()`),
command id and correlation id (the flow it belongs to: see "Telemetry"), as upstream's does, for state kept by commit time (a daily limit, say). In a proof the commit time
and `decide`'s `cx.now()` are one time per command, any time, so code that reads the clock is proved for every
time (see [Proving an aggregate's rules](proving-rules.md)). <!-- test: prove/tests/rules/clock.rs::a_rule_over_code_that_reads_the_clock_is_proved_for_every_time -->

`decide` gets a `Cx` besides the state and the command (upstream's `DecideContext`): the clock (`cx.now()`), the
id the command was sent under (`cx.command_id()`, which its events' envelopes carry too), for an aggregate's
command its instance's version before it (`cx.version()`: a decision reads each instance's from its slot), what
the request context the command declares (`cx.context()`) and the decide span (`cx.annotate`). In a proof the id
and the version are any, and so is the request context.

`rejected` and `replied` type-check against the last `when`: they take only that command's `Rejection` and `Reply`.

A step names a block as upstream's does, by its value: a view, a stream, a query, a saga, a signal and a
compaction are unit types (`.view(AccountSummary, "a-1", ..)`, `.saga(ExecuteTransfer, "t-1", ..)`). An
external operation's type is its input, so the steps about calls name it as a type (`.succeed::<Score>(..)`). A
query's input, a saga's input and a signal's value are anything that converts into them (`.query(TodoById, "t-1",
..)`). Every other call that names a block names it the same way (see "Conventions").

| Step | What it does |
| --- | --- |
| `given(ref, events)` | Records history. It reaches views, never policies. <!-- test: tests/stories/story/steps.rs::history_reaches_views_but_never_policies --> |
| `when(command)` / `when_as(id, command)` | Sends a command (under `story:<step>`, or the id given), then runs every policy and saga until the model settles. Sent again under its id, a command is answered its first receipt and decided no more, so nothing it caused runs again; another command under the id is not applied, and is rejected as upstream's `CommandIdReused` (assert it with `reused(id)`). <!-- test: tests/runs/command_ids.rs::a_command_sent_again_under_its_id_is_answered_its_first_receipt_and_decided_no_more --> <!-- test: tests/runs/command_ids.rs::another_command_under_a_taken_id_is_not_applied_and_is_rejected_as_reused --> |
| `then(ref, events)` / `then_nothing(ref)` | The next events committed on that stream. Every committed event needs one. <!-- test: tests/stories/story/reports.rs::fails_on_a_committed_event_no_step_asserts --> |
| `any_order([..])` / `in_order([..])` | Group events inside a `then` when the model does not order them. They nest. Beside other events, list them in a tuple, as upstream's `then(ref, [anyOrder(..), new Recorded()])`: `then(&all, (any_order([..]), Recorded { .. }))`. |
| `rejected(r)` / `replied(v)` | The last command's rejection or reply. An unasserted rejection fails the story. <!-- test: tests/stories/story/steps.rs::fails_on_an_unasserted_rejection --> |
| `state(ref, expected)` / `state_is(ref, fn)` | An aggregate's state: the whole state, a pattern (`Matches`), or a predicate. |
| `view(V, key, expected)` / `view_is` / `view_none(V, key)` | A view key's state, the same way. |
| `emitted(V, key, events)` / `emitted_nothing` / `emitted_is` | The events a view key emitted, in order (each a value or a pattern), or a predicate over its `Emission`s. |
| `streamed(St, key, entries)` / `streamed_nothing(St, key)` | The next entries appended to a stream key since the last `streamed` on it (each a value or a pattern); later ones stay new. <!-- test: tests/bank/projections.rs::streamed_reads_from_where_the_last_step_left_off --> |
| `read(V, key, expected)` / `read_none(V, key)` / `read_rejected(V, key)`, `peek(St, key, expected)` / `peek_none(St, key)` / `peek_rejected(St, key)` | Read a view key's state, or a stream key's latest entry, as a client does, as the services provided so far: the validator lets the reader through and it matches (a value or a pattern), or the key holds nothing (no event reached it: upstream's read answers `null`), or the validator refuses the reader (assert with `rejected` next). A list of a stream key's entries is read through a `Host` (`entries_as`): upstream's story reads none as a client. |
| `query(Q, input, expected)` / `query_is` / `query_rejected` | Ask a query as the services provided so far: its answer matches (a value or a pattern), passes a check, or it refuses the caller (assert with `rejected` next; unasserted, the story fails). <!-- test: tests/bank/queries.rs::a_story_fails_on_a_query_rejection_no_step_asserts --> A paged query answers its first page at its default size. <!-- test: tests/bank/queries.rs::a_paged_query_asked_for_one_answer_answers_its_first_page_at_its_default_size --> |
| `query_page(Q, input, page, expected)` / `query_rows` / `query_page_is` / `query_page_rejected` | The same for one page of a paged query (`PageOptions::new().after(cursor).take(n)`); `query_rows` expects the page's rows. A query that answers one result has no pages: these do not compile for it. |
| `provide(service)` / `provide_with(fn)` | Stands in for middleware: a command or a query that declares it (its `context`) reads it with `cx.context()` (`ask.context()`); one sent without what it declares dies as its step runs, naming it (upstream refuses it at compile time: see [What is not ported](what-is-not-ported.md)). <!-- test: tests/stories/story/services.rs::a_command_sent_without_its_context_dies_naming_it --> |
| `clock(at)` / `advance(Duration)` | Moves time forward, to a `Timestamp` or its RFC 3339 text (`"2026-01-02T09:00:00Z"`, or a date): scheduled commands and saga waits that are due fire. A time before the clock's, or text that is no time, fails the step. <!-- test: tests/stories/story/clock.rs::the_clock_never_moves_back --> <!-- test: tests/stories/story/clock.rs::a_clock_step_that_is_not_a_time_fails --> |
| `call(\|op: &Op\| ..)`, `succeed` / `fail` / `die` | Check the arguments of a call to a stubbed operation, then answer it. `*_as("tag", ..)` when several wait. <!-- test: tests/stories/story/calls.rs::an_untagged_succeed_with_several_pending_calls_fails --> |
| `returned::<Op>(v)` / `failed::<Op>(e)` / `died::<Op>()` | How a real call (through `InMemory::adapter` or `adapter_exit`) ended. |
| `rewrite(ref, r)` / `rewrite_with(ref, r, options)` / `compact(ref, C)`, `quietly()` | Rewrite or compact an instance (see "Rewrites and compactions"); `quietly().rewrite(..)` hides the step from the `then`s after it. |
| `start(S, key, input)`, `signal(S, key, G, value)`, `saga(S, key, expected)` | Start a saga, complete a signal it waits on, check where a run is: a `SagaStatus` (`Died(defect)` must read the same), or `SagaExpected::Died` for any defect. <!-- test: tests/runs/saga_runs.rs::a_died_run_with_another_defect_fails_the_step --> <!-- test: tests/runs/saga_runs.rs::a_died_run_carries_its_defect --> |
| `with(steps)` | Adds a group of steps, a fn over a story written once for many (upstream's `asSam = Story.provide(CurrentActor, sam)`): `fn as_sam<R, L>(story: Story<R, L>) -> Story<R, L> { story.provide(..) }`, then `.with(as_sam)`. |

A story runs **every order of concurrent work that can matter**: when several units of work (a policy's reaction
to one event, sends and all; a saga's step, which ends at each command it sends; a scheduled command firing) are
ready at once and **conflict**, it replays once per order, and every run must pass. <!-- test: tests/stories/orders/ordering.rs::a_story_runs_each_order_of_two_writers_to_one_stream --> Two units conflict when one
writes what the other reads or writes. A unit writes the streams it commits to, the view keys and stream keys
those commits reach, what it rewrites or compacts, a saga run it starts or ends, a schedule it arms, cancels
or fires, a signal it completes and a subject's key it shreds; it reads the instance each command it sends is
decided on (accepted or refused) and each instance a decision reads, what it asks `Effects` for (`state`,
`view`, `entries`, a run's `status` or `result`), a signal its run waits for and a subject's key it opens with.
Units that do not conflict commute, and one order covers them. <!-- test: tests/runs/conflicts.rs::units_that_only_read_the_same_stream_commute --> <!-- test: tests/stories/orders/fan_out.rs::policies_that_commit_to_no_common_stream_run_in_one_order --> This is more than upstream explores, which counts
only the streams a unit committed to: here a command refused in one order and accepted in another, a unit that
reads what another writes, a shred racing an open and a signal racing the run that waits for it are tried both
ways (tests/runs/conflicts.rs). <!-- test: tests/runs/conflicts.rs::a_command_refused_in_one_order_is_accepted_in_another --> <!-- test: tests/runs/conflicts.rs::a_unit_that_reads_what_another_writes_runs_first_in_another_order --> <!-- test: tests/runs/conflicts.rs::a_shred_and_an_open_of_one_subject_run_both_ways --> <!-- test: tests/runs/conflicts.rs::a_signal_and_the_run_waiting_for_it_run_both_ways --> A failure in another order says which unit
ran before which. <!-- test: tests/stories/orders/ordering.rs::an_outcome_that_depends_on_the_order_fails_in_the_order_that_changes_it --> Units are known by where they came from (the policy, the event and the key; the saga run; the
scheduled command's id), so two alike in a report are still told apart.

A pattern stands in for an expected value where only some fields matter: implement `Matches<T>` for it, and its
`Debug` form is what a failure shows as expected. Every `Message` matches what equals it.

A field wrapped in `Redacted<T>` is compared by value but printed as `<redacted>`, in every report. <!-- test: tests/stories/failures/reports.rs::a_report_never_prints_a_redacted_value -->

A failure prints the whole story: <!-- test: tests/stories/story/reports.rs::a_failed_then_reports_every_step_and_the_events_so_far -->

```text
Then: on Account/a-1
  expected [MoneyWithdrawn { amount: 30, balance_after: 60 }]
  actual   [MoneyWithdrawn { amount: 30, balance_after: 70 }]

  ✓ 1 Given      Account/a-1: AccountOpened { customer_id: "sam", owner: "sam", tax_id: <redacted> }, MoneyDe…
  ✓ 2 When       WithdrawMoney { account_id: "a-1", amount: 30 }
  ✗ 3 Then       Account/a-1: expected MoneyWithdrawn { amount: 30, balance_after: 60 }
                              got      MoneyWithdrawn { amount: 30, balance_after: 70 }
  events so far
    Account/a-1: AccountOpened → MoneyDeposited → MoneyWithdrawn
```

A report writes values with `{:?}` and names steps by this crate's names. A model defined at run time can
change that with `Story::dialect` (see "Models defined at run time"); the wasm binding uses it to write as
upstream does.

