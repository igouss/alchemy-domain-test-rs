//! Fraud review (upstream's Bank.story.test.ts): a large withdrawal, or split ones over the daily
//! threshold, is scored by an external call; a high risk freezes the account, an outage nothing.

use super::{in_memory, opened};
use alchemy_domain_test::message::Matches;
use alchemy_domain_test::{Aggregate, Story, story};
use bank_domain::*;

/// Upstream: cloudflare-domain Bank.story.test.ts "a risky withdrawal freezes the account (an external system call suspends until answered)"
#[test]
#[story]
fn a_risky_withdrawal_freezes_the_account() {
    let a1 = Account::at("a-1");
    Story::new()
        .given(
            &a1,
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 90_000, balance_after: 90_000 }],
        )
        .provide(CurrentActor::Customer("c-1"))
        .when(WithdrawMoney { account_id: "a-1", amount: 60_000 })
        .then(&a1, [AccountEvent::MoneyWithdrawn { amount: 60_000, balance_after: 30_000 }])
        .call(Score { account_id: "a-1", amount: 60_000 })
        .succeed::<Score>(Scored { risk: 0.95 })
        .then(
            &a1,
            [AccountEvent::AccountFrozen {
                reason: "fraud risk 0.95",
                by: CurrentActor::System("FraudReview"),
            }],
        )
        .when(WithdrawMoney { account_id: "a-1", amount: 10 })
        .rejected(WithdrawRejection::Frozen { reason: "fraud risk 0.95" })
        .check_on(&in_memory());
}

/// A pattern of a score's arguments: the account it scores, whatever the amount.
#[derive(Debug)]
struct OfAccount(&'static str);

impl Matches<Score> for OfAccount {
    fn matches(&self, score: &Score) -> bool {
        score.account_id == self.0
    }
}

/// A call step given a pattern matches a call by the fields the pattern names, as upstream's
/// `Story.call(op, partialArgs)` does.
#[test]
#[story]
fn a_call_step_matches_a_call_by_the_fields_its_pattern_names() {
    let a1 = Account::at("a-1");
    Story::new()
        .given(
            &a1,
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 90_000, balance_after: 90_000 }],
        )
        .provide(CurrentActor::Customer("c-1"))
        .when(WithdrawMoney { account_id: "a-1", amount: 60_000 })
        .then(&a1, [AccountEvent::MoneyWithdrawn { amount: 60_000, balance_after: 30_000 }])
        .call(OfAccount("a-1"))
        .succeed::<Score>(Scored { risk: 0.1 })
        .then_nothing(&a1)
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "split withdrawals that cross the daily threshold are reviewed (a policy on a view)"
#[test]
#[story]
fn split_withdrawals_that_cross_the_daily_threshold_are_reviewed() {
    let a1 = Account::at("a-1");
    Story::new()
        .given(
            &a1,
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 90_000, balance_after: 90_000 }],
        )
        .provide(CurrentActor::Customer("c-1"))
        .when(WithdrawMoney { account_id: "a-1", amount: 30_000 })
        .when(WithdrawMoney { account_id: "a-1", amount: 30_000 })
        .then(
            &a1,
            [
                AccountEvent::MoneyWithdrawn { amount: 30_000, balance_after: 60_000 },
                AccountEvent::MoneyWithdrawn { amount: 30_000, balance_after: 30_000 },
            ],
        )
        .emitted(DailyOutflow, "a-1", [DailyOutflowExceeded { day: "2026-01-01", total: 60_000 }])
        .call(Score { account_id: "a-1", amount: 60_000 })
        .succeed::<Score>(Scored { risk: 0.1 })
        .then_nothing(&a1)
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "race: the account is closed while the fraud check is pending"
#[test]
#[story]
fn race_the_account_is_closed_while_the_fraud_check_is_pending() {
    let a1 = Account::at("a-1");
    Story::new()
        .given(
            &a1,
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 60_000, balance_after: 60_000 }],
        )
        .provide(CurrentActor::Customer("c-1"))
        .when(WithdrawMoney { account_id: "a-1", amount: 60_000 })
        .call(Score { account_id: "a-1", amount: 60_000 })
        .when(CloseAccount { account_id: "a-1" })
        .then(
            &a1,
            [
                AccountEvent::MoneyWithdrawn { amount: 60_000, balance_after: 0 },
                AccountEvent::AccountClosed,
            ],
        )
        .succeed::<Score>(Scored { risk: 0.95 })
        .then_nothing(&a1)
        .view_is(AccountSummary, "a-1", |summary| summary.closed)
        .check_on(&in_memory());
}

#[test]
#[story]
fn a_scoring_outage_freezes_nothing() {
    let a1 = Account::at("a-1");
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(
            &a1,
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 90_000, balance_after: 90_000 }],
        )
        .when(WithdrawMoney { account_id: "a-1", amount: 60_000 })
        .then(&a1, [AccountEvent::MoneyWithdrawn { amount: 60_000, balance_after: 30_000 }])
        .call(Score { account_id: "a-1", amount: 60_000 })
        .fail::<Score>(ScoringUnavailable)
        .then_nothing(&a1)
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "an unanswered external system call fails the story"
#[test]
#[story]
fn an_unanswered_external_system_call_fails_the_story() {
    let failed = Story::new()
        .given(
            &Account::at("a-1"),
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 90_000, balance_after: 90_000 }],
        )
        .provide(CurrentActor::Customer("c-1"))
        .when(WithdrawMoney { account_id: "a-1", amount: 60_000 })
        .outcome_on(&in_memory())
        .unwrap_err();
    assert_eq!(
        failed.reason(),
        "unanswered external system calls at the end of the story: [FraudCheck.score(Score { account_id: \"a-1\", amount: 60000 })]"
    );
}
