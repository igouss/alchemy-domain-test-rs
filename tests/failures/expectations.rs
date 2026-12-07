//! A step whose expectation does not hold fails, and shows what it expected:
//! events, a rejection, a reply, a state, a pattern, a clock set back.

use super::{failure, in_memory, withdraw};
use alchemy_domain_test::message::Matches;
use alchemy_domain_test::prelude::*;
use bank_domain::*;

#[test]
#[story]
fn the_wrong_events_show_expected_and_got() {
    let a1 = Account::at("a-1");
    let failed = failure(
        &Story::new()
            .given(&a1, [AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }])
            .when(withdraw(30))
            .then(&a1, [AccountEvent::MoneyWithdrawn { amount: 30, balance_after: 60 }]),
    );
    assert_eq!(
        failed.reason(),
        "Then: on Account/a-1\n  expected [MoneyWithdrawn { amount: 30, balance_after: 60 }]\n  actual   [MoneyWithdrawn { amount: 30, balance_after: 70 }]"
    );
    assert_eq!(
        failed.to_string(),
        [
            "Then: on Account/a-1",
            "  expected [MoneyWithdrawn { amount: 30, balance_after: 60 }]",
            "  actual   [MoneyWithdrawn { amount: 30, balance_after: 70 }]",
            "",
            "  ✓ 1 Given      Account/a-1: MoneyDeposited { amount: 100, balance_after: 100 }",
            "  ✓ 2 When       WithdrawMoney { account_id: \"a-1\", amount: 30 }",
            "  ✗ 3 Then       Account/a-1: expected MoneyWithdrawn { amount: 30, balance_after: 60 }",
            "                              got      MoneyWithdrawn { amount: 30, balance_after: 70 }",
            "  events so far",
            "    Account/a-1: MoneyDeposited → MoneyWithdrawn",
        ]
        .join("\n")
    );
}

#[test]
#[story]
fn the_wrong_rejection_reply_and_state_fail() {
    let a1 = Account::at("a-1");
    let failed = failure(&Story::new().when(withdraw(30)).rejected(WithdrawRejection::NotOwner));
    assert_eq!(
        failed.reason(),
        "Rejected: expected NotOwner, got InsufficientFunds { balance: 0, requested: 30 }"
    );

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

#[test]
#[story]
fn the_clock_only_moves_forward() {
    let a1 = Account::at("a-1");
    let failed = failure(
        &Story::new()
            .given(&a1, [AccountEvent::MoneyDeposited { amount: 5, balance_after: 5 }])
            .clock("2025-12-31T00:00:00Z"),
    );
    assert_eq!(
        failed.reason(),
        "Clock: the clock cannot move back, from 2026-01-01T00:00:00.000Z to 2025-12-31T00:00:00.000Z"
    );
    // Before anything has run, the story may start at any time.
    Story::new()
        .provide(CurrentActor::System)
        .clock("2020-01-01")
        .given(&a1, [AccountEvent::MoneyDeposited { amount: 5, balance_after: 5 }])
        .check_on(&in_memory());
}

#[test]
#[story]
fn a_clock_at_text_that_is_not_a_time_fails_the_step() {
    let story = Story::new().clock("soon").when(DepositMoney { account_id: "a-1", amount: 5 });
    let failed = story.outcome_on(&in_memory()).expect_err("soon is no time");
    assert_eq!(failed.reason(), "Clock: soon is not a time");
    assert_eq!((failed.step(), failed.steps().len()), (1, 2));
    assert_eq!(
        story.to_string(),
        [
            "Story::new()",
            "    .clock(\"soon\")",
            "    .when(DepositMoney { account_id: \"a-1\", amount: 5 })",
        ]
        .join("\n")
    );
}

/// A pattern: any balance at least this high.
#[derive(Debug)]
struct AtLeast(i64);

impl Matches<AccountState> for AtLeast {
    fn matches(&self, actual: &AccountState) -> bool {
        actual.balance >= self.0
    }
}

#[test]
#[story]
fn a_pattern_matches_part_of_a_state_and_shows_itself() {
    let a1 = Account::at("a-1");
    Story::new()
        .given(&a1, [AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }])
        .state(&a1, AtLeast(50))
        .check_on(&in_memory());
    let failed = failure(
        &Story::new()
            .given(&a1, [AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }])
            .state(&a1, AtLeast(500)),
    );
    assert_eq!(
        failed.reason(),
        "State: Account/a-1\n  expected AtLeast(500)\n  actual   AccountState { owner: None, balance: 100, flagged: false }"
    );
}
