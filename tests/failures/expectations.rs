//! A step whose expectation does not hold fails, and shows what it expected:
//! a rejection of a command that was accepted, a reply, a whole state, a
//! view key that exists or does not.

use super::failure;
use alchemy_domain_test::prelude::*;
use bank_domain::*;

#[test]
#[story]
fn the_wrong_rejection_reply_and_state_fail() {
    let a1 = Account::at("a-1");
    let failed = failure(
        &Story::new()
            .when(DepositMoney { account_id: "a-1", amount: 5 })
            .rejected(DepositRejection::AccountFrozen),
    );
    assert_eq!(failed.reason(), "Rejected: expected a rejection, the command was accepted");

    let failed = failure(
        &Story::new()
            .when(DepositMoney { account_id: "a-1", amount: 5 })
            .replied(Balance { balance: 6 })
            .then(&a1, [AccountEvent::MoneyDeposited { amount: 5, balance_after: 5 }]),
    );
    assert_eq!(
        failed.reason(),
        "Replied: expected Balance { balance: 6 }, got Balance { balance: 5 }"
    );

    let failed = failure(
        &Story::new()
            .given(&a1, [AccountEvent::MoneyDeposited { amount: 5, balance_after: 5 }])
            .state(&a1, AccountState { balance: 6, ..AccountState::default() }),
    );
    assert_eq!(
        failed.reason(),
        "State: Account/a-1\n  expected AccountState { owner: None, balance: 6, flagged: false }\n  actual   AccountState { owner: None, balance: 5, flagged: false }"
    );

    let failed = failure(
        &Story::new()
            .given(&a1, [AccountEvent::MoneyDeposited { amount: 5, balance_after: 5 }])
            .view_none(AccountSummary, "a-1"),
    );
    assert_eq!(
        failed.reason(),
        "View: expected AccountSummary(a-1) to not exist, got Summary { balance: 5, movements: 1 }"
    );

    let failed =
        failure(&Story::new().view_is(AccountSummary, "a-1", |summary| summary.balance == 6));
    assert_eq!(failed.reason(), "View: AccountSummary(a-1) does not exist");
}
