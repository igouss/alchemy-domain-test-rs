use super::{in_memory, opened};
use alchemy_domain_test::prelude::*;
use bank_domain::*;

/// Upstream: cluster-domain Bank.story.test.ts "a customer opens an account for themselves"
#[test]
#[story]
fn a_customer_opens_an_account_for_themselves() {
    Story::new()
        .provide(CurrentActor::Customer("c-1"))
        .when(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" })
        .then(&Account::at("a-1"), [opened("c-1")])
        .view_is(AccountSummary, "a-1", |summary| {
            summary.customer_id == Some(Str::new("c-1"))
                && summary.owner == Some(Str::new("sam"))
                && summary.balance == 0
        })
        .check_on(&in_memory());
}

/// Upstream: cluster-domain Bank.story.test.ts "an account id is opened once"
#[test]
#[story]
fn an_account_id_is_opened_once() {
    Story::new()
        .given(&Account::at("a-1"), [opened("c-1")])
        .provide(CurrentActor::Customer("c-2"))
        .when(OpenAccount { account_id: "a-1", owner: "alex", tax_id: "tax-alex" })
        .rejected(OpenRejection::AlreadyOpen)
        .check_on(&in_memory());
}

/// Upstream: cluster-domain Bank.story.test.ts "only a customer opens an account"
#[test]
#[story]
fn only_a_customer_opens_an_account() {
    Story::new()
        .provide(CurrentActor::System("ops"))
        .when(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" })
        .rejected(OpenRejection::NotACustomer)
        .check_on(&in_memory());
}

/// Upstream: cluster-domain Bank.story.test.ts "deposits and withdrawals reply with the new balance"
#[test]
#[story]
fn deposits_and_withdrawals_reply_with_the_new_balance() {
    let a1 = Account::at("a-1");
    Story::new()
        .given(&a1, [opened("c-1")])
        .provide(CurrentActor::Customer("c-1"))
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
        .view_is(AccountSummary, "a-1", |summary| summary.balance == 70 && summary.movements == 2)
        .check_on(&in_memory());
}

/// Upstream: cluster-domain Bank.story.test.ts "an overdraft is rejected with the balance"
#[test]
#[story]
fn an_overdraft_is_rejected_with_the_balance() {
    Story::new()
        .given(
            &Account::at("a-1"),
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 50, balance_after: 50 }],
        )
        .provide(CurrentActor::Customer("c-1"))
        .when(WithdrawMoney { account_id: "a-1", amount: 80 })
        .rejected(WithdrawRejection::InsufficientFunds { balance: 50, requested: 80 })
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "withdraw replies with the new balance and updates projections"
#[test]
#[story]
fn withdraw_replies_with_the_new_balance_and_updates_projections() {
    let a1 = Account::at("a-1");
    Story::new()
        .given(
            &a1,
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .provide(CurrentActor::Customer("c-1"))
        .when(WithdrawMoney { account_id: "a-1", amount: 30 })
        .then(&a1, [AccountEvent::MoneyWithdrawn { amount: 30, balance_after: 70 }])
        .replied(Balance { balance: 70 })
        .view_is(AccountSummary, "a-1", |summary| summary.balance == 70)
        .emitted(
            Statement,
            "a-1",
            [
                StatementLine { kind: LineKind::Deposit, amount: 100, balance: 100 },
                StatementLine { kind: LineKind::Withdrawal, amount: 30, balance: 70 },
            ],
        )
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "overdraft is rejected with evidence"
#[test]
#[story]
fn overdraft_is_rejected_with_evidence() {
    Story::new()
        .given(
            &Account::at("a-1"),
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 50, balance_after: 50 }],
        )
        .provide(CurrentActor::Customer("c-1"))
        .when(WithdrawMoney { account_id: "a-1", amount: 80 })
        .rejected(WithdrawRejection::InsufficientFunds { balance: 50, requested: 80 })
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "an unasserted rejection fails the story"
#[test]
#[story]
fn an_unasserted_rejection_fails_the_story() {
    let failed = Story::new()
        .given(
            &Account::at("a-1"),
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 1, balance_after: 1 }],
        )
        .provide(CurrentActor::Customer("c-1"))
        .when(WithdrawMoney { account_id: "a-1", amount: 5 })
        .outcome_on(&in_memory())
        .unwrap_err();
    assert_eq!(
        failed.reason(),
        "the command was rejected with InsufficientFunds, which no step asserts"
    );
}

/// Upstream: cluster-domain Bank.story.test.ts "a customer can't touch someone else's account"
#[test]
#[story]
fn a_customer_cant_touch_someone_elses_account() {
    Story::new()
        .given(&Account::at("a-1"), [opened("c-1")])
        .provide(CurrentActor::Customer("c-2"))
        .when(DepositMoney { account_id: "a-1", amount: 10 })
        .rejected(DepositRejection::NotOwner)
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "a customer can't withdraw from someone else's account"
#[test]
#[story]
fn a_customer_cant_withdraw_from_someone_elses_account() {
    Story::new()
        .given(
            &Account::at("a-1"),
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .provide(CurrentActor::Customer("c-2"))
        .when(WithdrawMoney { account_id: "a-1", amount: 30 })
        .rejected(WithdrawRejection::NotOwner)
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "the daily limit uses the story clock"
#[test]
#[story]
fn the_daily_limit_uses_the_story_clock() {
    Story::new()
        .clock("2026-10-09T09:00:00Z")
        .given(
            &Account::at("a-1"),
            [
                opened("c-1"),
                AccountEvent::MoneyDeposited { amount: 300_000, balance_after: 300_000 },
            ],
        )
        .provide(CurrentActor::Customer("c-1"))
        .when(WithdrawMoney { account_id: "a-1", amount: 40_000 })
        .when(WithdrawMoney { account_id: "a-1", amount: 40_000 })
        .call(|score: &Score| score.account_id == "a-1" && score.amount == 80_000)
        .succeed::<Score>(Scored { risk: 0.1 })
        .when(WithdrawMoney { account_id: "a-1", amount: 30_000 })
        .rejected(WithdrawRejection::DailyLimitExceeded { remaining: 20_000 })
        .clock("2026-10-10T00:00:01Z")
        .when(WithdrawMoney { account_id: "a-1", amount: 30_000 })
        .then(
            &Account::at("a-1"),
            [
                AccountEvent::MoneyWithdrawn { amount: 40_000, balance_after: 260_000 },
                AccountEvent::MoneyWithdrawn { amount: 40_000, balance_after: 220_000 },
                AccountEvent::MoneyWithdrawn { amount: 30_000, balance_after: 190_000 },
            ],
        )
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "freezing twice records nothing"
#[test]
#[story]
fn freezing_twice_records_nothing() {
    let a1 = Account::at("a-1");
    Story::new()
        .given(
            &a1,
            [
                opened("c-1"),
                AccountEvent::AccountFrozen {
                    reason: "kyc",
                    by: CurrentActor::System("support-7"),
                },
            ],
        )
        .provide(CurrentActor::System("support-7"))
        .when(FreezeAccount { account_id: "a-1", reason: "again" })
        .then_nothing(&a1)
        .state_is(&a1, |account| {
            matches!(account, AccountState::Open(open) if open.frozen == Some(Str::new("kyc")))
        })
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "a settlement on a closed account can't be rejected, so it is refunded"
#[test]
#[story]
fn a_settlement_on_a_closed_account_cant_be_rejected_so_it_is_refunded() {
    let a1 = Account::at("a-1");
    Story::new()
        .given(&a1, [opened("c-1"), AccountEvent::AccountClosed])
        .when(RecordSettlement { account_id: "a-1", settlement_id: "st_1", amount: 500 })
        .then(&a1, [AccountEvent::SettlementOnClosedAccount { settlement_id: "st_1", amount: 500 }])
        .call(|refund: &Refund| refund.settlement_id == "st_1" && refund.amount == 500)
        .succeed::<Refund>(Refunded { refund_id: "re_1" })
        .emitted_is(AccountActivity, "a-1", |entries| {
            matches!(
                entries.last().map(|entry| &entry.event),
                Some(AccountEvent::SettlementOnClosedAccount { .. })
            )
        })
        .check_on(&in_memory());
}

#[test]
#[story]
fn a_view_folds_the_events_it_is_given() {
    let a1 = Account::at("a-1");
    Story::new()
        .view_none(AccountSummary, "a-1")
        .given(
            &a1,
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .when(DepositMoney { account_id: "a-1", amount: 50 })
        .then(&a1, [AccountEvent::MoneyDeposited { amount: 50, balance_after: 150 }])
        .view_is(AccountSummary, "a-1", |summary| summary.balance == 150)
        .view_is(AccountSummary, "a-1", |summary| summary.movements == 2)
        .view_none(AccountSummary, "a-2")
        .check_on(&in_memory());
}
