use alchemy_domain_test::prelude::*;
use bank_domain::*;
use std::time::Duration;

fn story() -> Story {
    Story::new(bank()).stub::<Score>()
}

fn opened(owner: &str) -> AccountEvent {
    AccountEvent::AccountOpened {
        owner: owner.into(),
        tax_id: Redacted::new(format!("tax-{owner}").into()),
    }
}
fn deposited(amount: i64, balance_after: i64) -> AccountEvent {
    AccountEvent::MoneyDeposited {
        amount: amount.into(),
        balance_after: balance_after.into(),
    }
}
fn withdrawn(amount: i64, balance_after: i64) -> AccountEvent {
    AccountEvent::MoneyWithdrawn {
        amount: amount.into(),
        balance_after: balance_after.into(),
    }
}
fn withdraw(account: &str, amount: i64) -> WithdrawMoney {
    WithdrawMoney {
        account_id: account.into(),
        amount: amount.into(),
    }
}
fn deposit(account: &str, amount: i64) -> DepositMoney {
    DepositMoney {
        account_id: account.into(),
        amount: amount.into(),
    }
}

#[test]
fn withdraws_within_the_balance_and_refuses_beyond_it() {
    let a1 = Account::at("a-1");
    story()
        .scenario()
        .given(&a1, [opened("sam"), deposited(100, 100)])
        .provide(CurrentActor::Customer("sam".into()))
        .when(withdraw("a-1", 30))
        .then(&a1, [withdrawn(30, 70)])
        .replied(Balance { balance: 70.into() })
        .when(withdraw("a-1", 100))
        .rejected(WithdrawRejection::InsufficientFunds {
            balance: 70.into(),
            requested: 100.into(),
        })
        .then_nothing(&a1)
        .state_is(&a1, |account| account.balance == 70)
        .state_is(&a1, |account| !account.flagged)
        .check();
}

#[test]
fn only_the_owner_may_withdraw() {
    let a1 = Account::at("a-1");
    story()
        .scenario()
        .given(&a1, [opened("sam"), deposited(100, 100)])
        .provide(CurrentActor::Customer("alex".into()))
        .when(withdraw("a-1", 10))
        .rejected(WithdrawRejection::NotOwner)
        .provide_with(|sent| {
            Ok(CurrentActor::Customer(if sent.targets[0].key() == "a-1" {
                "sam".into()
            } else {
                "nobody".into()
            }))
        })
        .when(withdraw("a-1", 10))
        .then(&a1, [withdrawn(10, 90)])
        .check();
}

#[test]
fn a_view_folds_the_events_it_is_given() {
    let a1 = Account::at("a-1");
    story()
        .scenario()
        .view_none::<AccountSummary>("a-1")
        .given(&a1, [deposited(100, 100)])
        .when(deposit("a-1", 50))
        .then(&a1, [deposited(50, 150)])
        .view_is::<AccountSummary>("a-1", |summary| summary.balance == 150)
        .view_is::<AccountSummary>("a-1", |summary| summary.movements == 2)
        .view_none::<AccountSummary>("a-2")
        .check();
}

#[test]
fn a_risky_withdrawal_flags_the_account() {
    let a1 = Account::at("a-1");
    story()
        .scenario()
        .given(&a1, [deposited(5000, 5000)])
        .when(withdraw("a-1", 2000))
        .then(&a1, [withdrawn(2000, 3000)])
        .call(|score: &Score| score.account_id == "a-1")
        .succeed::<Score>(Scored { risk: 95.into() })
        .then(&a1, [AccountEvent::AccountFlagged { risk: 95.into() }])
        .state_is(&a1, |account| account.flagged)
        .check();
}

#[test]
fn a_scoring_outage_flags_nothing() {
    let a1 = Account::at("a-1");
    story()
        .scenario()
        .given(&a1, [deposited(5000, 5000)])
        .when(withdraw("a-1", 2000))
        .then(&a1, [withdrawn(2000, 3000)])
        .call(|score: &Score| score.amount == 2000)
        .fail::<Score>(ScoringUnavailable)
        .then_nothing(&a1)
        .check();
}

#[test]
fn calls_are_named_when_several_wait() {
    let (a1, a2) = (Account::at("a-1"), Account::at("a-2"));
    story()
        .scenario()
        .given(&a1, [deposited(5000, 5000)])
        .given(&a2, [deposited(5000, 5000)])
        .when(withdraw("a-1", 1000))
        .when(withdraw("a-2", 1000))
        .then(&a1, [withdrawn(1000, 4000)])
        .then(&a2, [withdrawn(1000, 4000)])
        .call_as("first", |score: &Score| score.account_id == "a-1")
        .call_as("second", |score: &Score| score.account_id == "a-2")
        .succeed_as::<Score>("second", Scored { risk: 99.into() })
        .succeed_as::<Score>("first", Scored { risk: 1.into() })
        .then(&a2, [AccountEvent::AccountFlagged { risk: 99.into() }])
        .then_nothing(&a1)
        .check();
}

#[test]
fn a_transfer_moves_money_between_two_accounts() {
    let (a1, a2, t1) = (Account::at("a-1"), Account::at("a-2"), Transfer::at("t-1"));
    story()
        .scenario()
        .given(&a1, [opened("sam"), deposited(500, 500)])
        .when(RequestTransfer {
            transfer_id: "t-1".into(),
            from: "a-1".into(),
            to: "a-2".into(),
            amount: 200.into(),
        })
        .then(&a1, [withdrawn(200, 300)])
        .then(&a2, [deposited(200, 200)])
        .then(
            &t1,
            [
                TransferEvent::TransferRequested {
                    from: "a-1".into(),
                    to: "a-2".into(),
                    amount: 200.into(),
                },
                TransferEvent::TransferCompleted,
            ],
        )
        .saga::<ExecuteTransfer>("t-1", SagaStatus::Completed(()))
        .saga::<ExecuteTransfer>("t-2", SagaStatus::NotStarted)
        .check();
}

#[test]
fn a_transfer_the_destination_refuses_is_refunded() {
    let (a1, a2, t1) = (Account::at("a-1"), Account::at("a-2"), Transfer::at("t-1"));
    story()
        .scenario()
        .given(&a1, [deposited(500, 500)])
        .given(&a2, [AccountEvent::AccountFlagged { risk: 90.into() }])
        .when(RequestTransfer {
            transfer_id: "t-1".into(),
            from: "a-1".into(),
            to: "a-2".into(),
            amount: 200.into(),
        })
        // The compensation ran: the money went out and came back.
        .then(&a1, [withdrawn(200, 300), deposited(200, 500)])
        .then_nothing(&a2)
        .then(
            &t1,
            [
                TransferEvent::TransferRequested {
                    from: "a-1".into(),
                    to: "a-2".into(),
                    amount: 200.into(),
                },
                TransferEvent::TransferFailed {
                    reason: "destination refused".into(),
                },
            ],
        )
        .saga::<ExecuteTransfer>(
            "t-1",
            SagaStatus::Rejected(TransferRefused::DestinationRefused),
        )
        .check();
}

#[test]
fn a_large_transfer_waits_for_approval() {
    let (a1, a2, t1) = (Account::at("a-1"), Account::at("a-2"), Transfer::at("t-1"));
    story()
        .scenario()
        .given(&a1, [deposited(9000, 9000)])
        .when(RequestTransfer {
            transfer_id: "t-1".into(),
            from: "a-1".into(),
            to: "a-2".into(),
            amount: 6000.into(),
        })
        .then(
            &t1,
            [TransferEvent::TransferRequested {
                from: "a-1".into(),
                to: "a-2".into(),
                amount: 6000.into(),
            }],
        )
        .saga::<ExecuteTransfer>("t-1", SagaStatus::Running)
        .signal::<ExecuteTransfer, Approval>("t-1", true)
        // The withdrawal is large, so the fraud policy scores it while the saga goes on.
        .call(|score: &Score| score.account_id == "a-1" && score.amount == 6000)
        .succeed::<Score>(Scored { risk: 3.into() })
        .then(&a1, [withdrawn(6000, 3000)])
        .then(&a2, [deposited(6000, 6000)])
        .then(&t1, [TransferEvent::TransferCompleted])
        .saga::<ExecuteTransfer>("t-1", SagaStatus::Completed(()))
        .check();
}

#[test]
fn a_large_transfer_nobody_approves_times_out() {
    let (a1, t1) = (Account::at("a-1"), Transfer::at("t-1"));
    story()
        .scenario()
        .given(&a1, [deposited(9000, 9000)])
        .when(RequestTransfer {
            transfer_id: "t-1".into(),
            from: "a-1".into(),
            to: "a-2".into(),
            amount: 6000.into(),
        })
        .then(
            &t1,
            [TransferEvent::TransferRequested {
                from: "a-1".into(),
                to: "a-2".into(),
                amount: 6000.into(),
            }],
        )
        .advance(Duration::from_secs(3600))
        .saga::<ExecuteTransfer>("t-1", SagaStatus::Running)
        .clock(Timestamp::parse("2026-01-02T00:00:00Z").expect("a time"))
        .then(
            &t1,
            [TransferEvent::TransferFailed {
                reason: "not approved".into(),
            }],
        )
        .then_nothing(&a1)
        .saga::<ExecuteTransfer>("t-1", SagaStatus::Rejected(TransferRefused::NotApproved))
        .check();
}

#[test]
fn a_saga_is_started_from_outside_the_model() {
    let (a1, a2) = (Account::at("a-1"), Account::at("a-2"));
    story()
        .scenario()
        .given(&a1, [deposited(50, 50)])
        .start::<ExecuteTransfer>(
            "t-9",
            TransferInput {
                from: "a-1".into(),
                to: "a-2".into(),
                amount: 20.into(),
            },
        )
        .then(&a1, [withdrawn(20, 30)])
        .then(&a2, [deposited(20, 20)])
        .then_nothing(&Transfer::at("t-9"))
        .saga::<ExecuteTransfer>("t-9", SagaStatus::Completed(()))
        .check();
}

#[test]
fn the_bank_keeps_its_rules() {
    let report = Verify::new(&story())
        .commands([
            act(deposit("a-1", 700)),
            act(deposit("a-1", 20_000)),
            act(withdraw("a-1", 400)),
            act(withdraw("a-1", 1500)),
            act(RequestTransfer {
                transfer_id: "t-1".into(),
                from: "a-1".into(),
                to: "a-2".into(),
                amount: 300.into(),
            }),
            act(RequestTransfer {
                transfer_id: "t-2".into(),
                from: "a-1".into(),
                to: "a-2".into(),
                amount: 6000.into(),
            }),
        ])
        .answers::<Score>([
            Ok(Scored { risk: 5.into() }),
            Ok(Scored { risk: 99.into() }),
            Err(ScoringUnavailable),
        ])
        .depth(3)
        .walks(50, 10)
        .run()
        .expect("no sequence breaks a rule");
    assert_eq!(
        report.to_string(),
        [
            "  ✓ Account.NeverOverdrawn (invariant): checked, looked at 295 times",
            "  ✓ Account.AFlaggedAccountStaysFlagged (transition): checked, looked at 295 times",
            "  ✓ Bank.EveryTransferEnds (eventually): checked, looked at 308 times",
            "  ✓ Bank.ATransferCompletes (sometimes): reached, looked at 118 times",
            "  308 sequences run",
        ]
        .join("\n")
    );
}
