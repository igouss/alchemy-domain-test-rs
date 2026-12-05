//! A story fails on everything it does not account for, and says where.

mod support;

use alchemy_domain_test::*;
use support::*;

fn deposited(amount: i64, balance_after: i64) -> AccountEvent {
    AccountEvent::MoneyDeposited {
        amount,
        balance_after,
    }
}
fn withdraw(amount: i64) -> WithdrawMoney {
    WithdrawMoney {
        account_id: "a-1".into(),
        amount,
    }
}

fn failure(scenario: Scenario<impl Sized>) -> StoryFailure {
    scenario.outcome().expect_err("the story fails")
}

#[test]
fn an_event_no_step_asserts_fails_the_story() {
    let a1 = Account::at("a-1");
    let failed = failure(
        story()
            .scenario()
            .given(&a1, [deposited(100, 100)])
            .when(withdraw(30))
            .replied(Balance { balance: 70 }),
    );
    assert_eq!(failed.step, 3);
    assert_eq!(
        failed.reason,
        "committed events no step asserts (assert them with then): Account/a-1: MoneyWithdrawn { amount: 30, balance_after: 70 } (from step 2)"
    );
    assert_eq!(
        failed.message,
        [
            failed.reason.as_str(),
            "",
            "  ✓ 1 Given      Account/a-1: MoneyDeposited { amount: 100, balance_after: 100 }",
            "  ✓ 2 When       WithdrawMoney { account_id: \"a-1\", amount: 30 }",
            "  ✓ 3 Replied    Balance { balance: 70 }",
            "  ✗   end        Account/a-1: MoneyWithdrawn { amount: 30, balance_after: 70 } (from step 2)",
            "  events so far",
            "    Account/a-1: MoneyDeposited → MoneyWithdrawn",
        ]
        .join("\n")
    );
}

#[test]
fn a_rejection_no_step_asserts_fails_the_story() {
    let a1 = Account::at("a-1");
    let failed = failure(story().scenario().when(withdraw(30)).then_nothing(&a1));
    assert_eq!(failed.step, 1);
    assert_eq!(
        failed.reason,
        "the command was rejected with InsufficientFunds, which no step asserts"
    );
    assert!(failed.message.contains("  ✗ 1 When       WithdrawMoney { account_id: \"a-1\", amount: 30 }\n                 rejected InsufficientFunds { balance: 0, requested: 30 }"), "{failed}");
    assert_eq!(failed.steps[1].status, StepStatus::NotRun);
}

#[test]
fn the_wrong_events_show_expected_and_got() {
    let a1 = Account::at("a-1");
    let failed = failure(
        story()
            .scenario()
            .given(&a1, [deposited(100, 100)])
            .when(withdraw(30))
            .then(
                &a1,
                [AccountEvent::MoneyWithdrawn {
                    amount: 30,
                    balance_after: 60,
                }],
            ),
    );
    assert!(failed.reason.starts_with("Then: on Account/a-1\n  expected [MoneyWithdrawn { amount: 30, balance_after: 60 }]\n  actual   [MoneyWithdrawn { amount: 30, balance_after: 70 }]"), "{failed}");
    assert!(failed.message.contains("  ✗ 3 Then       Account/a-1: expected MoneyWithdrawn { amount: 30, balance_after: 60 }\n                              got      MoneyWithdrawn { amount: 30, balance_after: 70 }"), "{failed}");
}

#[test]
fn the_wrong_rejection_reply_and_state_fail() {
    let a1 = Account::at("a-1");
    let failed = failure(
        story()
            .scenario()
            .when(withdraw(30))
            .rejected(WithdrawRejection::NotOwner),
    );
    assert_eq!(
        failed.reason,
        "Rejected: expected NotOwner, got InsufficientFunds { balance: 0, requested: 30 }"
    );

    let failed = failure(
        story()
            .scenario()
            .when(DepositMoney {
                account_id: "a-1".into(),
                amount: 5,
            })
            .rejected(DepositRejection::AccountFrozen),
    );
    assert_eq!(
        failed.reason,
        "Rejected: expected a rejection, the command was accepted"
    );

    let failed = failure(
        story()
            .scenario()
            .when(DepositMoney {
                account_id: "a-1".into(),
                amount: 5,
            })
            .replied(Balance { balance: 6 })
            .then(&a1, [deposited(5, 5)]),
    );
    assert_eq!(
        failed.reason,
        "Replied: expected Balance { balance: 6 }, got Balance { balance: 5 }"
    );

    let failed = failure(story().scenario().given(&a1, [deposited(5, 5)]).state(
        &a1,
        AccountState {
            balance: 6,
            ..AccountState::default()
        },
    ));
    assert!(
        failed
            .reason
            .starts_with("State: Account/a-1\n  expected AccountState { owner: None, balance: 6, flagged: false }"),
        "{failed}"
    );

    let failed = failure(
        story()
            .scenario()
            .given(&a1, [deposited(5, 5)])
            .view_none::<AccountSummary>("a-1"),
    );
    assert!(
        failed
            .reason
            .starts_with("View: expected AccountSummary(a-1) to not exist"),
        "{failed}"
    );

    let failed = failure(
        story()
            .scenario()
            .view_is::<AccountSummary>("a-1", |summary| summary.balance == 6),
    );
    assert_eq!(failed.reason, "View: AccountSummary(a-1) does not exist");
}

#[test]
fn every_external_call_is_accounted_for() {
    let a1 = Account::at("a-1");
    let base = || {
        story()
            .scenario()
            .given(&a1, [deposited(5000, 5000)])
            .when(withdraw(2000))
            .then(
                &a1,
                [AccountEvent::MoneyWithdrawn {
                    amount: 2000,
                    balance_after: 3000,
                }],
            )
    };

    let failed = failure(base());
    assert_eq!(
        failed.reason,
        "unanswered external system calls at the end of the story: [FraudCheck.score(Score { account_id: \"a-1\", amount: 2000 })]"
    );

    let failed = failure(base().succeed::<Score>(Scored { risk: 1 }));
    assert_eq!(
        failed.reason,
        "Answer: FraudCheck.score(Score { account_id: \"a-1\", amount: 2000 }) is answered before a call step checks its arguments"
    );

    let failed = failure(base().call(|score: &Score| score.account_id == "a-2"));
    assert_eq!(
        failed.reason,
        "Call: no unmatched pending call to FraudCheck.score passes the check; pending: [Score { account_id: \"a-1\", amount: 2000 }]"
    );

    let failed = failure(
        base()
            .call::<Score>(|_| true)
            .succeed_as::<Score>("x", Scored { risk: 1 }),
    );
    assert_eq!(
        failed.reason,
        "Answer: no pending call is named \"x\"; named: none"
    );

    let failed = failure(
        base()
            .call::<Score>(|_| true)
            .returned::<Score>(Scored { risk: 1 }),
    );
    assert_eq!(
        failed.reason,
        "Returned: FraudCheck.score is stubbed; answer its calls with succeed, fail or die"
    );
}

#[test]
fn a_defect_in_a_call_fails_the_policy() {
    let a1 = Account::at("a-1");
    let failed = failure(
        story()
            .scenario()
            .given(&a1, [deposited(5000, 5000)])
            .when(withdraw(2000))
            .then(
                &a1,
                [AccountEvent::MoneyWithdrawn {
                    amount: 2000,
                    balance_after: 3000,
                }],
            )
            .call::<Score>(|_| true)
            .die::<Score>("socket closed"),
    );
    assert_eq!(failed.step, 5);
    assert_eq!(
        failed.reason,
        "a policy failed: policy FraudScreening ← MoneyWithdrawn (Account/a-1#2) died: socket closed"
    );
}

#[test]
fn the_clock_only_moves_forward() {
    let a1 = Account::at("a-1");
    let failed = failure(
        story()
            .scenario()
            .given(&a1, [deposited(5, 5)])
            .clock("2025-12-31T00:00:00Z"),
    );
    assert_eq!(
        failed.reason,
        "Clock: the clock cannot move back, from 2026-01-01T00:00:00.000Z to 2025-12-31T00:00:00.000Z"
    );
    let failed = failure(story().scenario().clock("next tuesday"));
    assert_eq!(failed.reason, "Clock: next tuesday is not a time");
    // Before anything has run, the story may start at any time.
    story()
        .scenario()
        .provide(CurrentActor::System)
        .clock("2020-01-01")
        .given(&a1, [deposited(5, 5)])
        .check();
}

#[test]
fn a_command_of_an_aggregate_the_model_lacks_fails_the_step() {
    let model = Model::new("Tiny").aggregate::<Transfer>().build().unwrap();
    let failed = failure(
        Story::new(model)
            .scenario()
            .when(withdraw(1))
            .rejected(WithdrawRejection::NotOwner),
    );
    assert_eq!(
        failed.reason,
        "When: the model Tiny has no aggregate Account to decide WithdrawMoney"
    );
}

#[test]
fn a_declaration_lists_every_problem() {
    let error = Model::new("Broken")
        .aggregate::<Transfer>()
        .aggregate::<Transfer>()
        .view::<AccountSummary, Account>()
        .policy(FraudScreening)
        .build()
        .err()
        .expect("not well defined");
    assert_eq!(
        error.to_string(),
        "the model Broken is not well defined:\n  - two aggregates are named Transfer\n  - the view AccountSummary folds Account, which is not an aggregate of the model\n  - the policy FraudScreening reacts to Account, which is not an aggregate of the model"
    );
}
