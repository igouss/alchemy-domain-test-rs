//! The bank's stories, their values written with bare literals.

use alchemy_domain_test::host::{Host, block_on};
use alchemy_domain_test::prelude::*;
use bank_domain::*;

#[test]
#[story]
fn deposits_and_replies_with_the_balance() {
    let account = Account::at("a-1");
    Story::new(bank())
        .scenario()
        .given(&account, [AccountEvent::MoneyDeposited { amount: 50, balance_after: 50 }])
        .when(DepositMoney { account_id: "a-1", amount: 100 })
        .then(&account, [AccountEvent::MoneyDeposited { amount: 100, balance_after: 150 }])
        .replied(Balance { balance: 150 })
        .when(DepositMoney { account_id: "a-1", amount: 20_000 })
        .rejected(DepositRejection::TooLarge { max: 10_000 })
        .check();
}

#[test]
#[story]
fn the_owner_withdraws_within_the_balance() {
    let a1 = Account::at("a-1");
    Story::new(bank())
        .stub::<Score>()
        .scenario()
        .given(
            &a1,
            [
                AccountEvent::AccountOpened { owner: "sam", tax_id: "tax-sam" },
                AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 },
            ],
        )
        .provide(CurrentActor::Customer("sam"))
        .when(WithdrawMoney { account_id: "a-1", amount: 30 })
        .then(&a1, [AccountEvent::MoneyWithdrawn { amount: 30, balance_after: 70 }])
        .replied(Balance { balance: 70 })
        .when(WithdrawMoney { account_id: "a-1", amount: 100 })
        .rejected(WithdrawRejection::InsufficientFunds { balance: 70, requested: 100 })
        .state(&a1, AccountState { owner: Some("sam"), balance: 70, ..AccountState::default() })
        .check();
}

#[test]
#[story]
fn an_account_brought_forward_overdrawn_refuses_a_withdrawal() {
    let a1 = Account::at("a-1");
    Story::new(bank())
        .scenario()
        .given(
            &a1,
            [AccountEvent::BalanceBroughtForward { owner: None, balance: -20, flagged: false }],
        )
        .when(WithdrawMoney { account_id: "a-1", amount: 10 })
        .rejected(WithdrawRejection::InsufficientFunds { balance: -20, requested: 10 })
        .when(DepositMoney { account_id: "a-1", amount: 50 })
        .then(&a1, [AccountEvent::MoneyDeposited { amount: 50, balance_after: 30 }])
        .replied(Balance { balance: 30 })
        .check();
}

#[test]
#[story]
fn variables_stand_beside_literals() {
    let a1 = Account::at("a-1");
    let amount = Int::new(30);
    Story::new(bank())
        .scenario()
        .given(&a1, [AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }])
        .when(WithdrawMoney { account_id: "a-1", amount })
        .then(&a1, [AccountEvent::MoneyWithdrawn { amount, balance_after: amount + 40 }])
        .replied(Balance { balance: amount + 40 })
        .check();
}

#[test]
#[story]
fn a_transfer_moves_money_between_two_accounts() {
    let (a1, a2, t1) = (Account::at("a-1"), Account::at("a-2"), Transfer::at("t-1"));
    Story::new(bank())
        .stub::<Score>()
        .scenario()
        .given(&a1, [AccountEvent::MoneyDeposited { amount: 500, balance_after: 500 }])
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
        .saga::<ExecuteTransfer>("t-1", SagaStatus::Completed(()))
        .check();
}

#[test]
#[story]
fn the_ledger_totals_the_movements() {
    let a1 = Account::at("a-1");
    Story::new(bank())
        .scenario()
        .when(DepositMoney { account_id: "a-1", amount: 100 })
        .then(&a1, [AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }])
        .when(DepositMoney { account_id: "a-1", amount: 50 })
        .then(&a1, [AccountEvent::MoneyDeposited { amount: 50, balance_after: 150 }])
        .replied(Balance { balance: 150 })
        .query::<AccountTotal>(ForAccount { account: "a-1" }, Total { total: 150, movements: 2 })
        .check();
}

#[test]
#[story]
fn a_host_answers_as_assert_eq_expects() {
    let host = Host::builder(bank()).build().unwrap();
    host.send(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }).unwrap();
    for amount in [10, 20, 30] {
        host.send(DepositMoney { account_id: "a-1", amount: Int::new(amount) }).unwrap();
    }
    block_on(host.settle()).unwrap();
    assert_eq!(
        host.query::<AccountTotal>(ForAccount { account: "a-1" }).unwrap(),
        Total { total: 60, movements: 3 }
    );
    assert_eq!(
        host.state(&Account::at("a-1")),
        AccountState { owner: Some("sam"), balance: 60, flagged: false }
    );
}
