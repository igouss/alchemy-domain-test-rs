use alchemy_domain_test::prelude::*;
use bank_domain::*;
use std::time::Duration;

fn in_memory() -> InMemory {
    InMemory::new(bank()).stub::<Score>()
}

fn opened(owner: &str) -> AccountEvent {
    AccountEvent::AccountOpened {
        owner: owner.into(),
        tax_id: Redacted::new(format!("tax-{owner}").into()),
    }
}

/// Upstream: cluster-domain Bank.story.test.ts "an account id is opened once"
#[test]
#[story]
fn an_account_id_is_opened_once() {
    Story::new()
        .given(&Account::at("a-1"), [opened("sam")])
        .when(OpenAccount { account_id: "a-1", owner: "alex", tax_id: "tax-alex" })
        .rejected(AlreadyOpen)
        .check_on(&in_memory());
}

/// Upstream: cluster-domain Bank.story.test.ts "deposits and withdrawals reply with the new balance"
#[test]
#[story]
fn deposits_and_withdrawals_reply_with_the_new_balance() {
    let a1 = Account::at("a-1");
    Story::new()
        .given(&a1, [opened("sam")])
        .provide(CurrentActor::Customer("sam"))
        .when(DepositMoney { account_id: "a-1", amount: 100 })
        .replied(Balance { balance: 100 })
        .when(WithdrawMoney { account_id: "a-1", amount: 30 })
        .replied(Balance { balance: 70 })
        .then(
            &a1,
            [
                AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 },
                AccountEvent::MoneyWithdrawn { amount: 30, balance_after: 70 },
            ],
        )
        .view(AccountSummary, "a-1", Summary { balance: 70, movements: 2 })
        .check_on(&in_memory());
}

/// Upstream: cluster-domain Bank.story.test.ts "an overdraft is rejected with the balance"
#[test]
#[story]
fn an_overdraft_is_rejected_with_the_balance() {
    Story::new()
        .given(
            &Account::at("a-1"),
            [opened("sam"), AccountEvent::MoneyDeposited { amount: 50, balance_after: 50 }],
        )
        .provide(CurrentActor::Customer("sam"))
        .when(WithdrawMoney { account_id: "a-1", amount: 80 })
        .rejected(WithdrawRejection::InsufficientFunds { balance: 50, requested: 80 })
        .check_on(&in_memory());
}

/// Upstream: cluster-domain Bank.story.test.ts "a customer can't touch someone else's account"
#[test]
#[story]
fn a_customer_cant_touch_someone_elses_account() {
    Story::new()
        .given(&Account::at("a-1"), [opened("sam")])
        .provide(CurrentActor::Customer("alex"))
        .when(WithdrawMoney { account_id: "a-1", amount: 10 })
        .rejected(WithdrawRejection::NotOwner)
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "freezing twice records nothing"
#[test]
#[story]
fn flagging_twice_records_nothing() {
    let a1 = Account::at("a-1");
    Story::new()
        .given(&a1, [opened("sam"), AccountEvent::AccountFlagged { risk: 90 }])
        .when(FlagAccount { account_id: "a-1", risk: 95 })
        .then_nothing(&a1)
        .state_is(&a1, |account| account.flagged)
        .check_on(&in_memory());
}

#[test]
#[story]
fn a_view_folds_the_events_it_is_given() {
    let a1 = Account::at("a-1");
    Story::new()
        .view_none(AccountSummary, "a-1")
        .given(&a1, [AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }])
        .when(DepositMoney { account_id: "a-1", amount: 50 })
        .then(&a1, [AccountEvent::MoneyDeposited { amount: 50, balance_after: 150 }])
        .view_is(AccountSummary, "a-1", |summary| summary.balance == 150)
        .view_is(AccountSummary, "a-1", |summary| summary.movements == 2)
        .view_none(AccountSummary, "a-2")
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "a risky withdrawal freezes the account (an external system call suspends until answered)"
#[test]
#[story]
fn a_risky_withdrawal_flags_the_account() {
    let a1 = Account::at("a-1");
    Story::new()
        .given(&a1, [AccountEvent::MoneyDeposited { amount: 5000, balance_after: 5000 }])
        .when(WithdrawMoney { account_id: "a-1", amount: 2000 })
        .then(&a1, [AccountEvent::MoneyWithdrawn { amount: 2000, balance_after: 3000 }])
        .call(|score: &Score| score.account_id == "a-1")
        .succeed::<Score>(Scored { risk: 95 })
        .then(&a1, [AccountEvent::AccountFlagged { risk: 95 }])
        .state_is(&a1, |account| account.flagged)
        .check_on(&in_memory());
}

#[test]
#[story]
fn a_scoring_outage_flags_nothing() {
    let a1 = Account::at("a-1");
    Story::new()
        .given(&a1, [AccountEvent::MoneyDeposited { amount: 5000, balance_after: 5000 }])
        .when(WithdrawMoney { account_id: "a-1", amount: 2000 })
        .then(&a1, [AccountEvent::MoneyWithdrawn { amount: 2000, balance_after: 3000 }])
        .call(|score: &Score| score.amount == 2000)
        .fail::<Score>(ScoringUnavailable)
        .then_nothing(&a1)
        .check_on(&in_memory());
}

/// Upstream: cluster-domain Bank.story.test.ts "a transfer debits the source, credits the destination and completes"
#[test]
#[story]
fn a_transfer_moves_money_between_two_accounts() {
    let (a1, a2, t1) = (Account::at("a-1"), Account::at("a-2"), Transfer::at("t-1"));
    Story::new()
        .given(
            &a1,
            [opened("sam"), AccountEvent::MoneyDeposited { amount: 500, balance_after: 500 }],
        )
        .when(RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: 200 })
        .then(&a1, [AccountEvent::MoneyWithdrawn { amount: 200, balance_after: 300 }])
        .then(&a2, [AccountEvent::MoneyDeposited { amount: 200, balance_after: 200 }])
        .then(
            &t1,
            [
                TransferEvent::TransferRequested { from: "a-1", to: "a-2", amount: 200 },
                TransferEvent::TransferCompleted,
            ],
        )
        .saga(ExecuteTransfer, "t-1", SagaStatus::Completed(()))
        .saga(ExecuteTransfer, "t-2", SagaStatus::NotStarted)
        .check_on(&in_memory());
}

/// Upstream: cluster-domain Bank.story.test.ts "a transfer to an unopened account is refunded"
#[test]
#[story]
fn a_transfer_the_destination_refuses_is_refunded() {
    let (a1, a2, t1) = (Account::at("a-1"), Account::at("a-2"), Transfer::at("t-1"));
    Story::new()
        .given(&a1, [AccountEvent::MoneyDeposited { amount: 500, balance_after: 500 }])
        .given(&a2, [AccountEvent::AccountFlagged { risk: 90 }])
        .when(RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: 200 })
        // The compensation ran: the money went out and came back.
        .then(
            &a1,
            [
                AccountEvent::MoneyWithdrawn { amount: 200, balance_after: 300 },
                AccountEvent::MoneyDeposited { amount: 200, balance_after: 500 },
            ],
        )
        .then_nothing(&a2)
        .then(
            &t1,
            [
                TransferEvent::TransferRequested { from: "a-1", to: "a-2", amount: 200 },
                TransferEvent::TransferFailed { reason: "destination refused" },
            ],
        )
        .saga(ExecuteTransfer, "t-1", SagaStatus::Rejected(TransferRefused::DestinationRefused))
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "a large transfer waits for a support agent's approval"
#[test]
#[story]
fn a_large_transfer_waits_for_approval() {
    let (a1, a2, t1) = (Account::at("a-1"), Account::at("a-2"), Transfer::at("t-1"));
    Story::new()
        .given(&a1, [AccountEvent::MoneyDeposited { amount: 9000, balance_after: 9000 }])
        .when(RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: 6000 })
        .then(&t1, [TransferEvent::TransferRequested { from: "a-1", to: "a-2", amount: 6000 }])
        .saga(ExecuteTransfer, "t-1", SagaStatus::Running)
        .signal(ExecuteTransfer, "t-1", Approval, true)
        // The withdrawal is large, so the fraud policy scores it while the saga goes on.
        .call(|score: &Score| score.account_id == "a-1" && score.amount == 6000)
        .succeed::<Score>(Scored { risk: 3 })
        .then(&a1, [AccountEvent::MoneyWithdrawn { amount: 6000, balance_after: 3000 }])
        .then(&a2, [AccountEvent::MoneyDeposited { amount: 6000, balance_after: 6000 }])
        .then(&t1, [TransferEvent::TransferCompleted])
        .saga(ExecuteTransfer, "t-1", SagaStatus::Completed(()))
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "an unapproved transfer expires when its approval window closes"
#[test]
#[story]
fn a_large_transfer_nobody_approves_times_out() {
    let (a1, t1) = (Account::at("a-1"), Transfer::at("t-1"));
    Story::new()
        .given(&a1, [AccountEvent::MoneyDeposited { amount: 9000, balance_after: 9000 }])
        .when(RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: 6000 })
        .then(&t1, [TransferEvent::TransferRequested { from: "a-1", to: "a-2", amount: 6000 }])
        .advance(Duration::from_secs(3600))
        .saga(ExecuteTransfer, "t-1", SagaStatus::Running)
        .clock("2026-01-02T00:00:00Z")
        .then(&t1, [TransferEvent::TransferFailed { reason: "not approved" }])
        .then_nothing(&a1)
        .saga(ExecuteTransfer, "t-1", SagaStatus::Rejected(TransferRefused::NotApproved))
        .check_on(&in_memory());
}

#[test]
#[story]
fn a_saga_is_started_from_outside_the_model() {
    let (a1, a2) = (Account::at("a-1"), Account::at("a-2"));
    Story::new()
        .given(&a1, [AccountEvent::MoneyDeposited { amount: 50, balance_after: 50 }])
        .start(ExecuteTransfer, "t-9", TransferInput { from: "a-1", to: "a-2", amount: 20 })
        .then(&a1, [AccountEvent::MoneyWithdrawn { amount: 20, balance_after: 30 }])
        .then(&a2, [AccountEvent::MoneyDeposited { amount: 20, balance_after: 20 }])
        .then_nothing(&Transfer::at("t-9"))
        .saga(ExecuteTransfer, "t-9", SagaStatus::Completed(()))
        .check_on(&in_memory());
}

#[test]
#[story]
fn the_bank_keeps_its_rules() {
    let report = Verify::new(&in_memory())
        .commands([
            act(DepositMoney { account_id: "a-1", amount: 700 }),
            act(DepositMoney { account_id: "a-1", amount: 20_000 }),
            act(WithdrawMoney { account_id: "a-1", amount: 400 }),
            act(WithdrawMoney { account_id: "a-1", amount: 1500 }),
            act(RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: 300 }),
            act(RequestTransfer { transfer_id: "t-2", from: "a-1", to: "a-2", amount: 6000 }),
        ])
        .answers::<Score>([
            Ok(Scored { risk: 5 }),
            Ok(Scored { risk: 99 }),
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
