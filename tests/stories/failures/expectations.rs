//! A step whose expectation does not hold fails, and shows what it expected: a rejection, a
//! reply, a whole state, a view key.

use super::failure;
use crate::opened::opened_by;
use alchemy_domain_test::{Aggregate, Story, story};
use bank_domain::*;

#[test]
#[story]
fn the_wrong_rejection_reply_and_state_fail() {
    let a1 = Account::at("a-1");
    let failed = failure(
        &Story::new()
            .provide(CurrentActor::System("bank"))
            .given(&a1, [opened_by("sam")])
            .when(DepositMoney { account_id: "a-1", amount: 5 })
            .rejected(DepositRejection::NotOwner),
    );
    assert_eq!(failed.reason(), "Rejected: expected a rejection, the command was accepted");

    let failed = failure(
        &Story::new()
            .provide(CurrentActor::System("bank"))
            .given(&a1, [opened_by("sam")])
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
            .given(
                &a1,
                [opened_by("sam"), AccountEvent::MoneyDeposited { amount: 5, balance_after: 5 }],
            )
            .state(
                &a1,
                AccountState::Open(Open {
                    customer_id: "sam",
                    owner: "sam",
                    balance: 6,
                    frozen: None,
                    today: Today { day: "2026-01-01T00:00:00Z", withdrawn: 0 },
                }),
            ),
    );
    assert_eq!(
        failed.reason(),
        "State: Account/a-1\n  expected AccountState::Open(Open { customer_id: \"sam\", owner: \"sam\", balance: 6, frozen: None, today: Today { day: \"2026-01-01T00:00:00.000Z\", withdrawn: 0 } })\n  actual   AccountState::Open(Open { customer_id: \"sam\", owner: \"sam\", balance: 5, frozen: None, today: Today { day: \"2026-01-01T00:00:00.000Z\", withdrawn: 0 } })"
    );

    let failed = failure(
        &Story::new()
            .given(
                &a1,
                [opened_by("sam"), AccountEvent::MoneyDeposited { amount: 5, balance_after: 5 }],
            )
            .view_none(AccountSummary, "a-1"),
    );
    assert_eq!(
        failed.reason(),
        "View: expected AccountSummary(a-1) to not exist, got Summary { customer_id: Some(\"sam\"), owner: Some(\"sam\"), balance: 5, movements: 1, frozen: false, closed: false }"
    );

    let failed =
        failure(&Story::new().view_is(AccountSummary, "a-1", |summary| summary.balance == 6));
    assert_eq!(failed.reason(), "View: AccountSummary(a-1) does not exist");
}
