Up: [README.md](../README.md)

## Policies, sagas, external systems

A policy reacts to events and acts through `Effects`: it sends commands, calls external systems, starts sagas
and schedules commands. In a story an external operation is stubbed, and the story answers each call as a step,
so the story says what the outside world did:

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

A policy lists its sources on its type (aggregates, or a view's emitted events, `Emitted<V>`) and implements
`Reacts<S>` for each, as a view implements `Folds<S>`. It is registered by a factory that gets the run's
`Resources` (`.policy(|r| Notifier { outbox: r.shared() })`): a story runs once per order that can matter, and
each run builds its own policies, so no state leaks from one order into the next. <!-- test: tests/runs/fresh_runs.rs::a_policy_is_built_afresh_for_each_run_and_never_to_declare_it -->
A policy runs one trigger at a time per key (its source instance, unless `keys` routes it elsewhere). <!-- test: tests/runs/keyed_policies/one_source.rs::triggers_for_one_key_run_in_order_whatever_instance_they_come_from -->

### Sagas

A saga, a query and a compaction are named by other code (a story's steps, `Effects`, a host), so each is
declared apart from what runs it: the declaration is a unit
type (`#[derive(Saga)] struct ExecuteTransfer;`), and the implementation is any type that
`Executes<ExecuteTransfer>`, registered with its factory (`.saga(ExecuteTransfer, |r| Transfers { .. })`).

A run is given its key, its input and what its implementation holds, and nothing of what started it: no request
context of the story, policy or host that started it, which a run outlives. A command it sends that declares a context is sent with one the run gives itself,
`cx.with(CurrentActor::System(..))`. <!-- test: tests/runs/provided_services.rs::a_saga_run_is_given_nothing_the_story_that_starts_it_carries --> <!-- test: tests/runs/provided_services.rs::a_saga_run_gives_the_request_context_its_command_declares_itself -->

A step that must be undone should the run not complete registers its compensation once it is done:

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

A rejected, dead or interrupted run runs its compensations last-first, and every one runs even after one dies,
as finalizers do. <!-- test: tests/runs/saga_compensations/mod.rs::an_interrupted_run_undoes_its_steps_last_first_and_ends_interrupted --> <!-- test: tests/runs/saga_compensations/mod.rs::a_compensation_that_dies_does_not_stop_the_ones_registered_before_it -->
An interrupted typed run stops at the `.await` it waits on and is dropped, as a Rust future is cancelled; it ends
`Interrupted`, which is not a death, so a story need not assert it. <!-- test: tests/runs/saga_interrupts.rs::an_interrupted_run_stops_where_it_waits_and_the_story_need_not_assert_it -->

### External systems and defects

A call is answered by the story (`.call(..)`, then `.succeed`, `.fail` or `.die`), or by a real adapter
(`InMemory::adapter`), whose calls the story asserts with `.returned`, `.failed` or `.died`. A `Defect` is said in
words, which is how two compare, and may carry the value it died with
(`Defect::with_value`). A call that dies kills the policy or saga run that made it, as a defect in a real system
would. <!-- test: tests/stories/orders/calls.rs::a_real_call_that_dies_kills_its_run_and_is_asserted -->

`examples/bank` has a bank with views, policies and a transfer saga with a compensation, and `tests/` its stories.
