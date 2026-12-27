//! A step whose expectation does not hold fails, and shows what it expected: a rejection, a
//! reply, a whole state, a view key.

use super::failure;
use crate::opened::opened_by;
use alchemy_domain_test::query::PageOptions;
use alchemy_domain_test::story::Violation;
use alchemy_domain_test::{Aggregate, InMemory, Story, story};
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

#[test]
#[story]
fn all_six_predicate_methods_accept_bool_and_result_violation() {
    let a1 = Account::at("a-1");
    let opened = [
        opened_by("sam"),
        AccountEvent::MoneyDeposited { amount: 50, balance_after: 50 },
        AccountEvent::MoneyDeposited { amount: 25, balance_after: 75 },
        AccountEvent::AccountClosed,
    ];
    let base = || Story::new().provide(CurrentActor::Customer("sam")).given(&a1, opened.clone());

    base()
        .query_is(AccountTotal, ForAccount { account: "a-1" }, |total| total.total == 75)
        .query_page_is(
            AccountMovements,
            ForAccount { account: "a-1" },
            PageOptions::new(),
            |page| !page.entries.is_empty(),
        )
        .state_is(&a1, |state| {
            matches!(state, AccountState::Closed)
                .then_some(())
                .ok_or_else(|| Violation::new("expected closed"))
        })
        .view_is(AccountSummary, "a-1", |summary| {
            (summary.balance == 75).then_some(()).ok_or_else(|| Violation::new("wrong balance"))
        })
        .emitted_is(AccountActivity, "a-1", |entries| {
            (!entries.is_empty()).then_some(()).ok_or_else(|| Violation::new("no activity"))
        })
        .resource::<LedgerStore>(|_| Ok::<(), Violation>(()))
        .check_on(&InMemory::new(bank().unwrap()));

    assert_eq!(
        failure(&base().state_is(&a1, |_| false)).reason(),
        "State: Account/a-1 does not pass the check\n  actual   AccountState::Closed"
    );
    assert_eq!(
        failure(&base().state_is(&a1, |_| Err(Violation::new("bad state")))).reason(),
        "State: Account/a-1: bad state"
    );
    assert_eq!(
        failure(&base().view_is(AccountSummary, "a-1", |_| false)).reason(),
        "View: AccountSummary(a-1) does not pass the check\n  actual   Summary { customer_id: Some(\"sam\"), owner: Some(\"sam\"), balance: 75, movements: 2, frozen: false, closed: true }"
    );
    assert_eq!(
        failure(&base().view_is(AccountSummary, "a-1", |_| Err(Violation::new("bad view"))))
            .reason(),
        "View: AccountSummary(a-1): bad view"
    );
    assert_eq!(
        failure(&base().emitted_is(AccountActivity, "a-1", |_| false)).reason(),
        "Emitted: AccountActivity(a-1)\n  expected emissions that pass the check\n  actual   [AccountEvent::AccountClosed]"
    );
    assert_eq!(
        failure(&base().emitted_is(AccountActivity, "a-1", |_| Err(Violation::new("bad log"))))
            .reason(),
        "Emitted: AccountActivity(a-1): bad log"
    );
    assert_eq!(
        failure(&base().resource::<LedgerStore>(|_| false)).reason(),
        "Resource: LedgerStore does not pass the check"
    );
    assert_eq!(
        failure(&base().resource::<LedgerStore>(|_| Err(Violation::new("bad store")))).reason(),
        "Resource: LedgerStore: bad store"
    );
    assert_eq!(
        failure(&base().query_is(AccountTotal, ForAccount { account: "a-1" }, |_| false)).reason(),
        "Query: AccountTotal(ForAccount { account: \"a-1\" }) does not pass the check\n  actual   Total { total: 75, movements: 2 }"
    );
    assert_eq!(
        failure(&base().query_is(AccountTotal, ForAccount { account: "a-1" }, |_| Err(
            Violation::new("bad total")
        )))
        .reason(),
        "Query: bad total"
    );
    assert_eq!(
        failure(&base().query_page_is(
            AccountMovements,
            ForAccount { account: "a-1" },
            PageOptions::new().take(1),
            |page| page.entries.is_empty(),
        ))
        .reason(),
        "Query: AccountMovements(ForAccount { account: \"a-1\" }) does not pass the check\n  actual   Page { entries: [LedgerRow { id: \"Account/a-1:2\", account: \"a-1\", kind: MovementKind::Deposit, amount: 50 }], cursor: Some(\"Account/a-1:2\") }"
    );
    assert_eq!(
        failure(&base().query_page_is(
            AccountMovements,
            ForAccount { account: "a-1" },
            PageOptions::new().take(1),
            |_| Err(Violation::new("bad page")),
        ))
        .reason(),
        "Query: bad page"
    );
}
