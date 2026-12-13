Up: [README.md](../README.md)

## Policies, sagas, external systems

```rust
# use alchemy_domain_test::prelude::*;
# use bank_domain::{Account, AccountEvent, Cents, RecordSettlement, Refund, Refunded};
# fn opened(owner: &str) -> AccountEvent {
#     AccountEvent::AccountOpened { customer_id: owner.into(), owner: owner.into(), tax_id: Redacted::new(format!("tax-{owner}").into()) }
# }
#[derive(Debug, Policy)]
#[policy(sources(Account))]   // what it reacts to; it is named after its type
pub struct SettlementRefund;

impl Reacts<Account> for SettlementRefund {
    fn reacts_to(event: &AccountEvent) -> bool {
        matches!(event, AccountEvent::SettlementOnClosedAccount { .. })
    }

    async fn react(&self, cx: Effects, trigger: Trigger<Account>) {
        if let AccountEvent::SettlementOnClosedAccount { settlement_id, amount } = trigger.event {
            let Ok(_) = cx.call(Refund { settlement_id, amount }).await;   // Payments.refund
        }
    }
}
# let bank = Model::builder("Bank").aggregate(Account).policy(|_| SettlementRefund).build().unwrap();
# let a1 = Account::at("a-1");
# Story::new()
#     .given(&a1, [opened("sam"), AccountEvent::AccountClosed])
#     .when(RecordSettlement { account_id: "a-1".into(), settlement_id: "st_1".into(), amount: Cents::new(500) })
#     .then(&a1, [AccountEvent::SettlementOnClosedAccount { settlement_id: "st_1".into(), amount: Cents::new(500) }])
#     .call(Refund { settlement_id: "st_1".into(), amount: Cents::new(500) })
#     .succeed::<Refund>(Refunded { refund_id: "re_1".into() })
#     .check_on(&InMemory::new(bank).stub::<Refund>());
```

The bank's `FraudReview` reacts to a view's emitted events instead (`#[policy(sources(Emitted<DailyOutflow>))]`),
calls `FraudCheck.score`, and sends `FreezeAccount` as the system: `cx.with(CurrentActor::System(..))` provides a
service to what it sends, which carries none of the story's. <!-- test: tests/runs/provided_services.rs::what_a_policy_provides_around_its_send_reaches_decide --> <!-- test: tests/runs/provided_services.rs::a_policy_that_provides_nothing_sends_without_a_request_context -->

A policy is registered by a factory that gets the run's `Resources`, `.policy(|_| SettlementRefund)`, or
`.policy(|r| Notifier { outbox: r.shared() })` for one that holds something: each run builds its own (see
"Projections and streams"), and declaring it builds none. <!-- test: tests/runs/fresh_runs.rs::a_policy_is_built_afresh_for_each_run_and_never_to_declare_it --> A projection registers the same way. <!-- test: tests/runs/fresh_runs.rs::each_order_a_story_explores_writes_a_store_of_its_own --> A saga, a query
and a compaction are named elsewhere (by a story's steps, by `Effects`, by a host), so each is declared apart
from what runs it, as upstream's `make` is apart from its `toLayer`: the declaration is a unit type,
`#[derive(Saga)] #[saga(input = TransferInput, rejection = TransferRefused)] struct ExecuteTransfer;` (its input,
output and rejection, `()`, `()` and `Infallible` unless it says; a run waits on a `#[derive(Signal)]`), and its implementation
is any type that `Executes<ExecuteTransfer>`, registered with its factory,
`.saga(ExecuteTransfer, |r| Transfers { ledger: r.shared() })`, or `.saga(ExecuteTransfer, |_| ExecuteTransfer)`
for a declaration that runs itself. Queries (`Answers<Q>`) and compactions (`Compacts<C>`) are the same.

A run is given its key, its input and what its `Executes` value holds, and nothing of what started it: no request
context or service of a story's, a policy's, a saga's or a host's, as upstream's run is drained outside what its
starter provides and is given what its saga's Layer holds. <!-- test: tests/runs/provided_services.rs::a_saga_run_is_given_nothing_the_story_that_starts_it_carries --> <!-- test: tests/runs/provided_services.rs::a_saga_run_is_given_nothing_the_policy_or_saga_that_starts_it_provides --> <!-- test: tests/runs/provided_services.rs::a_saga_run_is_given_none_of_the_services_of_the_host_that_starts_it --> <!-- test: src/dynamic/binding/tests/declarations.rs::a_saga_run_is_given_nothing_a_dynamic_story_provides --> A command it
sends that declares a request context dies, as a policy's does, unless the run gives it itself, from what it holds: <!-- test: tests/runs/provided_services.rs::a_saga_run_gives_the_request_context_its_command_declares_itself -->

```rust
# use alchemy_domain_test::prelude::*;
# use alchemy_domain_test::saga::{Executes, Saga};
# use std::convert::Infallible;
# use bank_domain::*;
/// Freezes the account it runs for, as the bank's fraud review.
#[derive(Debug, Saga)]
struct Freezing;

impl Executes<Freezing> for Freezing {
    async fn run(&self, cx: Effects, account: String, (): ()) -> Result<(), Infallible> {
        let cx = cx.with(CurrentActor::System("FraudReview".into()));
        let _ = cx.send(FreezeAccount { account_id: account.into(), reason: "fraud".into() }).await;
        Ok(())
    }
}
```

`Effects` sends commands, calls operations, starts sagas, schedules commands, reads state and views, and in a
saga sleeps and waits for signals (`cx.wait_for(Approval, timeout)`). See `examples/bank` for a bank with views,
policies and a transfer saga with a compensation, and `tests/` for its stories.

`schedule(command, due).await` sends a command later: `due` is a `Timestamp`, a `Duration`, or a `Due` with an id of
the caller's (`Due::after(an_hour).id("expire:h-1")`). <!-- test: tests/runs/schedules.rs::a_scheduled_command_fires_when_it_is_due --> Scheduling under an id the instance already has replaces
that command, pending or already run, so a deadline can be armed again; without an id the command gets one
derived as a send's, and replaces nothing. <!-- test: tests/runs/schedules.rs::a_pending_timer_is_replaced_not_doubled --> <!-- test: tests/runs/schedules.rs::schedules_without_an_id_never_replace_each_other --> The `ScheduleReceipt` has the id; `unschedule(&instance, id)` cancels
the command, or says why it could not (`AlreadyExecuted`, `AlreadyCancelled`, `NotScheduled`), as upstream's
aggregate client does. <!-- test: tests/runs/schedules.rs::unscheduling_twice_or_what_was_never_scheduled_fails --> <!-- test: tests/runs/schedules.rs::a_release_after_the_command_fired_is_still_recorded --> Only an aggregate's command is scheduled: a decision's ends the task with a defect
(`TransferMoney cannot be scheduled`), as upstream's decision client dies. <!-- test: tests/verification/decisions/scheduling.rs::a_decisions_command_cannot_be_scheduled -->

`cx.start(S, key, input).await` returns the saga's `Run`, and `cx.saga(S, key).await` gets one started or not (a
saga the model does not run ends the task with a defect): `status()`, `signal(G, value)`
(the run gets the value when it waits for `G`, or at once if it does), and `result().await`, which waits for the
run to end (a run that dies takes the waiting task with it), as upstream's `Saga.Run` (Saga.ts) does. <!-- test: tests/runs/saga_runs.rs::a_run_that_dies_kills_the_policy_waiting_for_it --> <!-- test: tests/runs/saga_runs.rs::a_policy_that_starts_a_saga_the_model_lacks_dies -->
`interrupt()` stops a run where it waits (upstream's `run.interrupt`, its engine's `interrupt`): a run waiting on a
signal, a sleep, a call or another run's result stops there, and one between waits at its next; it ends
`SagaStatus::Interrupted`, which is no death, so a story need not assert it (a `SagaExpected::Died` does not match
it). <!-- test: tests/runs/saga_interrupts.rs::an_interrupted_run_stops_where_it_waits_and_the_story_need_not_assert_it --> <!-- test: tests/runs/saga_interrupts.rs::an_interrupted_run_is_not_one_that_died --> A run that has not started, or has ended, is left as it is. <!-- test: tests/runs/saga_interrupts.rs::interrupting_a_run_not_started_or_ended_leaves_it_as_it_is --> What waits for an interrupted run's result is
interrupted with it: a saga run ends interrupted too, and a policy's reaction fails the story (`policy P ← E (S#n)
was interrupted`), as upstream's interrupted reaction is one of its failures. <!-- test: tests/runs/saga_interrupts.rs::a_saga_waiting_for_an_interrupted_run_is_interrupted_with_it --> <!-- test: tests/runs/saga_interrupts.rs::a_policy_waiting_for_an_interrupted_run_fails_interrupted --> A typed saga is stopped at its
`.await` and dropped, as a Rust future is cancelled; a model the wasm binding defines is told instead, so it can stop
where it waits. <!-- test: tests/runs/saga_interrupts.rs::an_interrupted_run_stops_where_it_waits_and_the_story_need_not_assert_it --> <!-- test: src/dynamic/binding/tests/hosts.rs::an_interrupted_run_compensates_where_it_waits_and_ends_interrupted --> Among how a run ends, a death outranks a rejection, which outranks an interruption
(upstream's `statusOf`): an interrupted run that still returns its output ends interrupted. <!-- test: tests/runs/saga_compensations/mod.rs::a_run_interrupted_as_it_returns_its_output_undoes_its_steps --> <!-- test: tests/runs/saga_compensations/mod.rs::a_saga_whose_compensation_dies_reads_as_died --> <!-- test: tests/runs/saga_compensations/mod.rs::a_run_interrupted_as_it_is_refused_ends_rejected --> `Host::interrupt(S, key)`
does the same from outside. <!-- test: tests/runs/saga_interrupts.rs::a_host_interrupts_a_run_and_its_result_says_so -->

`cx.compensate(undo).await` undoes a step a saga run has done, should the run not complete (upstream's
`withCompensation`, Saga.ts): register it once the step is done. <!-- test: tests/runs/saga_compensations/mod.rs::an_interrupted_run_undoes_its_steps_last_first_and_ends_interrupted -->

```rust
# use alchemy_domain_test::prelude::*;
# use alchemy_domain_test::saga::{Executes, Saga, SagaStatus};
# use bank_domain::{Account, AccountEvent, Cents, CreditTransfer, CurrentActor, DebitTransfer, RefundTransfer, TransferInput, TransferRefused};
# fn opened(owner: &str) -> AccountEvent {
#     AccountEvent::AccountOpened { customer_id: owner.into(), owner: owner.into(), tax_id: Redacted::new(format!("tax-{owner}").into()) }
# }
# #[derive(Debug, Saga)]
# #[saga(input = TransferInput, rejection = TransferRefused)]
# struct MoveMoney;
# impl Executes<MoveMoney> for MoveMoney {
#     async fn run(&self, cx: Effects, key: String, input: TransferInput) -> Result<(), TransferRefused> {
#         let TransferInput { from, to, amount, requested_by, .. } = input;
#         let transfer_id = Str::from(key.as_str());
cx.send(DebitTransfer { account_id: from.clone(), transfer_id: transfer_id.clone(), amount, requested_by })
    .await
    .map_err(TransferRefused::Debit)?;
let refund = RefundTransfer { account_id: from, transfer_id: transfer_id.clone(), amount };
cx.compensate(move |cx| async move {
    let Ok(_) = cx.send(refund).await;   // put the money back
})
.await;
cx.send(CreditTransfer { account_id: to, transfer_id, amount }).await.map_err(|_| TransferRefused::DestinationClosed)?;
#         Ok(())
#     }
# }
# let bank = Model::builder("Bank").aggregate(Account).saga(MoveMoney, |_| MoveMoney).build().unwrap();
# let input = TransferInput {
#     from: "a-1".into(),
#     to: "a-2".into(),
#     amount: Cents::new(20),
#     requested_by: CurrentActor::Customer("sam".into()),
#     needs_approval: false,
# };
# let deposited = AccountEvent::MoneyDeposited { amount: Cents::new(50), balance_after: Int::new(50) };
# let (t9, amount) = (Str::new("t-9"), Cents::new(20));
# Story::new()
#     .given(&Account::at("a-1"), [opened("sam"), deposited])
#     .given(&Account::at("a-2"), [opened("kim")])
#     .start(MoveMoney, "t-9", input)
#     .then(&Account::at("a-1"), [AccountEvent::TransferDebited { transfer_id: t9.clone(), amount, balance_after: Int::new(30) }])
#     .then(&Account::at("a-2"), [AccountEvent::TransferCredited { transfer_id: t9, amount, balance_after: Int::new(20) }])
#     .saga(MoveMoney, "t-9", SagaStatus::Completed(()))
#     .check_on(&InMemory::new(bank));
```

When the run is rejected, dies or is interrupted, its compensations run last-first, each handed the run's
`Effects` (without the services a `with` gave the body), on the run's own task; then the run ends as it would
have. <!-- test: tests/runs/saga_compensations/mod.rs::an_interrupted_run_undoes_its_steps_last_first_and_ends_interrupted --> <!-- test: tests/runs/saga_compensations/mod.rs::a_run_that_dies_undoes_its_steps_and_ends_died_with_its_own_defect --> As upstream's are finalizers, no wait in a compensation is interrupted, and every one runs, even after one
dies (and one registered while they run). <!-- test: tests/runs/saga_compensations/mod.rs::a_compensation_that_dies_does_not_stop_the_ones_registered_before_it --> <!-- test: tests/runs/saga_compensations/mod.rs::a_compensation_registered_while_compensations_run_runs_too --> A run that died keeps its own defect; otherwise one whose compensation
dies ends `Died` with the first such defect, which a story must assert (`saga Unwind run t-1 died with compensation failed, which no
step asserts`). <!-- test: tests/runs/saga_compensations/mod.rs::a_run_that_dies_keeps_its_own_defect_over_its_compensations --> <!-- test: tests/runs/saga_compensations/mod.rs::a_saga_whose_compensation_dies_is_reported_as_a_death --> A run that completes runs none; one interrupted as it returns its output ends interrupted, and runs
them. <!-- test: tests/runs/saga_compensations/mod.rs::a_run_interrupted_as_it_returns_its_output_undoes_its_steps --> Outside a saga run, `compensate` ends the task with a defect (`a compensation is registered outside a saga
run`). <!-- test: tests/runs/saga_compensations/mod.rs::a_compensation_outside_a_saga_run_is_a_defect --> A run defined at run time registers them the same way. <!-- test: src/dynamic/binding/tests/hosts.rs::a_run_defined_at_run_time_runs_the_compensation_it_registered_when_interrupted --> One written in JavaScript undoes what it did itself
when its wait rejects with `INTERRUPTED`. <!-- test: src/dynamic/binding/tests/hosts.rs::an_interrupted_run_compensates_where_it_waits_and_ends_interrupted -->

A policy lists its sources (aggregates, or views' emitted events) and implements `Reacts<S>` for each, as a view
implements `Folds<S>`. It runs in order per key: its source instance, unless `keys` says otherwise (upstream's
policy `key` and `keyOf`). <!-- test: tests/runs/keyed_policies/one_source.rs::triggers_for_one_key_run_in_order_whatever_instance_they_come_from --> <!-- test: tests/runs/keyed_policies/one_source.rs::one_instances_triggers_run_in_order_by_default --> `fn keys(trigger: &Trigger<Booking>) -> Vec<To>` sends a trigger to other keys, each
optionally through a named route (`To::route("guest", id)`); the policy runs once per key and route, with them on
the `Trigger` (`trigger.key`, `trigger.route`), and triggers for one key run one at a time, whatever instance
(or source) they come from. <!-- test: tests/runs/keyed_policies/one_source.rs::triggers_for_one_key_run_in_order_whatever_instance_they_come_from --> A `Trigger` carries its event's envelope too: `seq`, `at`, and the `command_id` and
`correlation_id` of the command that recorded it (or that the view key emitting it folded). <!-- test: tests/runs/envelopes.rs::a_trigger_and_a_fold_carry_the_command_and_the_flow_of_their_event --> <!-- test: tests/runs/envelopes.rs::a_trigger_carries_its_events_sequence_number_and_commit_time --> <!-- test: tests/runs/envelopes.rs::a_trigger_a_view_emitted_carries_the_command_and_the_flow_its_key_folded -->
A policy over a wallet's deposits and the payments that move money out of it and into another (routes `out` and
`in`) runs once per wallet and route, and each wallet's triggers in turn. <!-- test: tests/runs/keyed_policies/two_sources.rs::a_keyed_policy_runs_per_route_over_two_sources --> <!-- test: tests/runs/keyed_policies/one_source.rs::triggers_for_one_key_run_in_order_whatever_instance_they_come_from -->

`all`, `join` and `race` wait on several effects at once, as upstream's `Effect.all`, `forEach` with
`concurrency` and `raceAll` do: two stubbed calls made in an `all` are both pending, in order, for the story to
answer in any order; a branch that dies kills the task; a stubbed call a lost `race` was waiting on is withdrawn. <!-- test: tests/stories/orders/calls.rs::a_policy_waits_on_several_calls_at_once --> <!-- test: tests/stories/orders/calls.rs::the_first_effect_to_end_wins_a_race --> A real call a
lost `race` was waiting on is dropped unfinished: it stays recorded with no end, so the story fails on it as
unasserted, and `returned` says it has not ended. <!-- test: tests/stories/orders/calls.rs::a_real_call_a_lost_race_waited_on_stays_unended -->

An adapter (`InMemory::adapter`) returns a `Result`; `InMemory::adapter_exit` returns an `Exit`, whose `Die(defect)`
kills the policy or saga run that made the call, as a defect in a real system would. <!-- test: tests/stories/orders/calls.rs::a_real_call_that_dies_kills_its_run_and_is_asserted --> <!-- test: tests/stories/story/real_calls.rs::asserts_that_a_real_call_died --> A `Defect` is said in words
(upstream's `String(defect)`, which is how two compare) and may carry the value it died with, any `Send + Sync` value
(`Defect::with_value(message, value)`, read back with `defect.value::<T>()`): a died run's status (`SagaStatus::Died`, `Host::status`, `Host::deaths`) keeps it, and a task waiting
for the run's result dies with that same defect, as upstream's `Run.result` does. <!-- test: tests/platform/host/control.rs::a_died_run_keeps_the_typed_value_it_died_with --> <!-- test: tests/runs/saga_runs.rs::a_run_that_dies_kills_the_policy_waiting_for_it -->

