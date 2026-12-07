//! Compensations (upstream's `withCompensation`, Saga.ts; Saga.test.ts): a
//! saga run that is rejected, dies or is interrupted undoes the steps it
//! did, last-first, then ends as it would have; a compensation that dies
//! ends the run died, after the others have run.

mod model;

use alchemy_domain_test::prelude::*;
use alchemy_domain_test::saga::SagaExpected;
use model::*;

#[test]
fn a_run_that_completes_undoes_nothing() {
    transfers::<MoveMoney>()
        .scenario()
        .given(&alice(), [WalletEvent::Opened { balance: 100 }])
        .given(&bob(), [WalletEvent::Opened { balance: 0 }])
        .when(request(40))
        .then(&t1(), [requested(40)])
        .then(&alice(), [debited(40)])
        .then(&bob(), [credited(40)])
        .saga::<MoveMoney>("t-1", SagaStatus::Completed(()))
        .check();
}

// Saga.test.ts, "a failed step undoes the steps before it".
#[test]
fn a_failed_step_undoes_the_steps_before_it() {
    transfers::<MoveMoney>()
        .scenario()
        .given(&alice(), [WalletEvent::Opened { balance: 100 }])
        .given(
            &bob(),
            [WalletEvent::Opened { balance: 0 }, WalletEvent::Closed],
        )
        .when(request(40))
        .then(&t1(), [requested(40)])
        .then(&alice(), [debited(40), refunded(40)])
        .then_nothing(&bob())
        .saga::<MoveMoney>("t-1", SagaStatus::Rejected(MoveRefused::DestinationClosed))
        .check();
}

// Saga.test.ts, "a refused first step rejects the saga".
#[test]
fn a_refused_first_step_rejects_the_run_with_nothing_to_undo() {
    transfers::<MoveMoney>()
        .scenario()
        .given(&alice(), [WalletEvent::Opened { balance: 10 }])
        .given(&bob(), [WalletEvent::Opened { balance: 0 }])
        .when(request(40))
        .then(&t1(), [requested(40)])
        .then_nothing(&alice())
        .saga::<MoveMoney>(
            "t-1",
            SagaStatus::Rejected(MoveRefused::Insufficient { balance: 10 }),
        )
        .check();
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Refused;

/// Its one step's compensation dies, and then it is refused.
#[derive(Debug, Default)]
pub struct Unwind;
impl Saga for Unwind {
    const NAME: &'static str = "Unwind";
    type Input = Move;
    type Output = ();
    type Rejection = Refused;
    async fn run(&self, cx: Effects, _: String, _: Move) -> Result<(), Refused> {
        cx.compensate(|cx| async move { cx.defect("compensation failed").await })
            .await;
        Err(Refused)
    }
}

// Saga.test.ts, "a saga whose compensation dies reads as Died".
#[test]
fn a_run_whose_compensation_dies_reads_as_died() {
    let unwound = || {
        transfers::<Unwind>()
            .scenario()
            .when(request(40))
            .then(&t1(), [requested(40)])
    };
    unwound().saga::<Unwind>("t-1", SagaExpected::Died).check();
    unwound()
        .saga::<Unwind>("t-1", SagaStatus::Died("compensation failed".into()))
        .check();
}

// Saga.test.ts, "a saga whose compensation dies is reported as a death".
#[test]
fn a_run_whose_compensation_dies_is_reported_as_a_death() {
    let failed = transfers::<Unwind>()
        .scenario()
        .when(request(40))
        .outcome()
        .expect_err("the run died");
    assert_eq!(
        failed.reason(),
        "saga Unwind run t-1 died with compensation failed, which no step asserts"
    );
}

/// What a run waits for before it credits.
#[derive(Debug)]
pub struct Approval;
impl Signal for Approval {
    const NAME: &'static str = "approval";
    type Value = bool;
}

/// Who is told a debit was undone.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Notify {
    pub amount: i64,
}
impl Operation for Notify {
    const SYSTEM: &'static str = "Mail";
    const NAME: &'static str = "notify";
    type Output = ();
    type Error = Never;
}

/// Debits twice, each undone by a refund that tells the owner first, then
/// waits for approval before it credits.
#[derive(Debug, Default)]
pub struct Hold;
impl Saga for Hold {
    const NAME: &'static str = "Hold";
    type Input = Move;
    type Output = ();
    type Rejection = Never;
    async fn run(&self, cx: Effects, key: String, input: Move) -> Result<(), Never> {
        for amount in [input.amount, 1] {
            let debit = Debit {
                id: input.from.clone(),
                transfer: key.clone(),
                amount,
            };
            if cx.send(debit).await.is_err() {
                return Ok(());
            }
            let (id, transfer) = (input.from.clone(), key.clone());
            cx.compensate(move |cx| async move {
                let _ = cx.call(Notify { amount }).await;
                let _ = cx
                    .send(Refund {
                        id,
                        transfer,
                        amount,
                    })
                    .await;
            })
            .await;
        }
        cx.wait::<Approval>().await;
        let credit = Credit {
            id: input.to,
            transfer: key,
            amount: input.amount,
        };
        let _ = cx.send(credit).await;
        Ok(())
    }
}

#[test]
fn an_interrupted_run_undoes_its_steps_last_first_and_ends_interrupted() {
    transfers::<Hold>()
        .stub::<Notify>()
        .scenario()
        .given(&alice(), [WalletEvent::Opened { balance: 100 }])
        .when(request(40))
        .then(&t1(), [requested(40)])
        .then(&alice(), [debited(40), debited(1)])
        .saga::<Hold>("t-1", SagaStatus::Running)
        .when(CancelTransfer { id: "t-1".into() })
        .then(&t1(), [TransferEvent::Cancelled])
        // The run is interrupted, but none of its compensations' waits is.
        .call(|notify: &Notify| notify.amount == 1)
        .succeed::<Notify>(())
        .then(&alice(), [refunded(1)])
        .call(|notify: &Notify| notify.amount == 40)
        .succeed::<Notify>(())
        .then(&alice(), [refunded(40)])
        .saga::<Hold>("t-1", SagaStatus::Interrupted)
        .check();
}

/// Debits, then asks the bank, whose answer may never come.
#[derive(Debug, Default)]
pub struct Ask;
impl Saga for Ask {
    const NAME: &'static str = "Ask";
    type Input = Move;
    type Output = ();
    type Rejection = Never;
    async fn run(&self, cx: Effects, key: String, input: Move) -> Result<(), Never> {
        let debit = Debit {
            id: input.from.clone(),
            transfer: key.clone(),
            amount: input.amount,
        };
        if cx.send(debit).await.is_err() {
            return Ok(());
        }
        let (id, transfer, amount) = (input.from, key, input.amount);
        cx.compensate(move |cx| async move {
            let _ = cx
                .send(Refund {
                    id,
                    transfer,
                    amount,
                })
                .await;
        })
        .await;
        let _ = cx.call(Notify { amount }).await;
        Ok(())
    }
}

#[test]
fn a_run_that_dies_undoes_its_steps_and_ends_died_with_its_own_defect() {
    transfers::<Ask>()
        .stub::<Notify>()
        .scenario()
        .given(&alice(), [WalletEvent::Opened { balance: 100 }])
        .when(request(40))
        .then(&t1(), [requested(40)])
        .then(&alice(), [debited(40)])
        .call(|notify: &Notify| notify.amount == 40)
        .die::<Notify>("socket closed")
        .then(&alice(), [refunded(40)])
        .saga::<Ask>("t-1", SagaStatus::Died("socket closed".into()))
        .check();
}

/// Registers a compensation, which only a saga run has.
#[derive(Debug, Default)]
pub struct Careless;
impl Policy for Careless {
    const NAME: &'static str = "Careless";
    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Transfer>();
    }
}
impl Reacts<Transfer> for Careless {
    async fn react(&self, cx: Effects, _: Trigger<Transfer>) {
        cx.compensate(|_| async {}).await;
    }
}

#[test]
fn a_compensation_outside_a_saga_run_is_a_defect() {
    let model = Model::builder("Careless")
        .aggregate::<Transfer>()
        .policy::<Careless>()
        .build()
        .unwrap();
    let failed = Story::new(model)
        .scenario()
        .when(request(40))
        .outcome()
        .expect_err("the policy died");
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy Careless ← Requested (Transfer/t-1#1) died: a compensation is registered outside a saga run"
    );
}

/// Debits, then is refused; the compensation registered last dies.
#[derive(Debug, Default)]
pub struct Spill;
impl Saga for Spill {
    const NAME: &'static str = "Spill";
    type Input = Move;
    type Output = ();
    type Rejection = Refused;
    async fn run(&self, cx: Effects, key: String, input: Move) -> Result<(), Refused> {
        let Move { from, amount, .. } = input;
        let debit = Debit {
            id: from.clone(),
            transfer: key.clone(),
            amount,
        };
        if cx.send(debit).await.is_err() {
            return Err(Refused);
        }
        cx.compensate(move |cx| async move {
            let _ = cx
                .send(Refund {
                    id: from,
                    transfer: key,
                    amount,
                })
                .await;
        })
        .await;
        cx.compensate(|cx| async move { cx.defect("compensation failed").await })
            .await;
        Err(Refused)
    }
}

// Effect closes a workflow's scope by running every finalizer, whichever fail.
#[test]
fn a_compensation_that_dies_does_not_stop_the_ones_registered_before_it() {
    transfers::<Spill>()
        .scenario()
        .given(&alice(), [WalletEvent::Opened { balance: 100 }])
        .when(request(40))
        .then(&t1(), [requested(40)])
        .then(&alice(), [debited(40), refunded(40)])
        .saga::<Spill>("t-1", SagaStatus::Died("compensation failed".into()))
        .check();
}

/// Debits, then asks the bank; undoing the debit dies.
#[derive(Debug, Default)]
pub struct Fumble;
impl Saga for Fumble {
    const NAME: &'static str = "Fumble";
    type Input = Move;
    type Output = ();
    type Rejection = Never;
    async fn run(&self, cx: Effects, key: String, input: Move) -> Result<(), Never> {
        let debit = Debit {
            id: input.from,
            transfer: key,
            amount: input.amount,
        };
        if cx.send(debit).await.is_err() {
            return Ok(());
        }
        cx.compensate(|cx| async move { cx.defect("refund failed").await })
            .await;
        let _ = cx
            .call(Notify {
                amount: input.amount,
            })
            .await;
        Ok(())
    }
}

// Upstream's workflow combines the body's cause before its compensations'
// (effect/dist/workflow/Workflow.js, `Cause.combine(result.exit.cause, closeCause)`),
// and a run reads as the first defect of it (Story.ts `exitJson`, `Cause.squash`).
#[test]
fn a_run_that_dies_keeps_its_own_defect_over_its_compensations() {
    transfers::<Fumble>()
        .stub::<Notify>()
        .scenario()
        .given(&alice(), [WalletEvent::Opened { balance: 100 }])
        .when(request(40))
        .then(&t1(), [requested(40)])
        .then(&alice(), [debited(40)])
        .call(|notify: &Notify| notify.amount == 40)
        .die::<Notify>("socket closed")
        .saga::<Fumble>("t-1", SagaStatus::Died("socket closed".into()))
        .check();
}

/// Debits, then interrupts its own run as it returns its output.
#[derive(Debug, Default)]
pub struct Quit;
impl Saga for Quit {
    const NAME: &'static str = "Quit";
    type Input = Move;
    type Output = ();
    type Rejection = Never;
    async fn run(&self, cx: Effects, key: String, input: Move) -> Result<(), Never> {
        let Move { from, amount, .. } = input;
        let debit = Debit {
            id: from.clone(),
            transfer: key.clone(),
            amount,
        };
        if cx.send(debit).await.is_err() {
            return Ok(());
        }
        let transfer = key.clone();
        cx.compensate(move |cx| async move {
            let _ = cx
                .send(Refund {
                    id: from,
                    transfer,
                    amount,
                })
                .await;
        })
        .await;
        cx.saga::<Quit>(key).await.interrupt();
        Ok(())
    }
}

#[test]
fn a_run_interrupted_as_it_returns_its_output_undoes_its_steps() {
    transfers::<Quit>()
        .scenario()
        .given(&alice(), [WalletEvent::Opened { balance: 100 }])
        .when(request(40))
        .then(&t1(), [requested(40)])
        .then(&alice(), [debited(40), refunded(40)])
        .saga::<Quit>("t-1", SagaStatus::Interrupted)
        .check();
}

/// Debits, then is refused; undoing the debit is registered as it undoes.
#[derive(Debug, Default)]
pub struct Late;
impl Saga for Late {
    const NAME: &'static str = "Late";
    type Input = Move;
    type Output = ();
    type Rejection = Refused;
    async fn run(&self, cx: Effects, key: String, input: Move) -> Result<(), Refused> {
        let Move { from, amount, .. } = input;
        let debit = Debit {
            id: from.clone(),
            transfer: key.clone(),
            amount,
        };
        if cx.send(debit).await.is_err() {
            return Err(Refused);
        }
        cx.compensate(move |cx| async move {
            cx.compensate(move |cx| async move {
                let _ = cx
                    .send(Refund {
                        id: from,
                        transfer: key,
                        amount,
                    })
                    .await;
            })
            .await;
        })
        .await;
        Err(Refused)
    }
}

#[test]
fn a_compensation_registered_while_compensations_run_runs_too() {
    transfers::<Late>()
        .scenario()
        .given(&alice(), [WalletEvent::Opened { balance: 100 }])
        .when(request(40))
        .then(&t1(), [requested(40)])
        .then(&alice(), [debited(40), refunded(40)])
        .saga::<Late>("t-1", SagaStatus::Rejected(Refused))
        .check();
}
