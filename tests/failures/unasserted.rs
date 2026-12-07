//! What no step accounts for fails the story: an event, a rejection, an
//! external call, a defect in a call.

use super::{deposited, failure, story, withdraw};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::story::StepStatus;
use bank_domain::*;

#[test]
fn an_event_no_step_asserts_fails_the_story() {
    let a1 = Account::at("a-1");
    let failed = failure(
        story()
            .scenario()
            .given(&a1, [deposited(100, 100)])
            .when(withdraw(30))
            .replied(Balance { balance: 70.into() }),
    );
    assert_eq!(failed.step(), 3);
    assert_eq!(
        failed.reason(),
        "committed events no step asserts (assert them with then): Account/a-1: MoneyWithdrawn { amount: 30, balance_after: 70 } (from step 2)"
    );
    assert_eq!(
        failed.to_string(),
        [
            failed.reason().as_str(),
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
    assert_eq!(failed.step(), 1);
    assert_eq!(
        failed.reason(),
        "the command was rejected with InsufficientFunds, which no step asserts"
    );
    assert_eq!(
        failed.to_string(),
        [
            "the command was rejected with InsufficientFunds, which no step asserts",
            "",
            "  ✗ 1 When       WithdrawMoney { account_id: \"a-1\", amount: 30 }",
            "                 rejected InsufficientFunds { balance: 0, requested: 30 }",
            "    2 Then       Account/a-1: nothing new",
            "  events so far",
            "    Account/a-1: nothing",
        ]
        .join("\n")
    );
    assert_eq!(failed.steps()[1].status, StepStatus::NotRun);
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
                    amount: 2000.into(),
                    balance_after: 3000.into(),
                }],
            )
    };

    let failed = failure(base());
    assert_eq!(
        failed.reason(),
        "unanswered external system calls at the end of the story: [FraudCheck.score(Score { account_id: \"a-1\", amount: 2000 })]"
    );

    let failed = failure(base().succeed::<Score>(Scored { risk: 1.into() }));
    assert_eq!(
        failed.reason(),
        "Answer: FraudCheck.score(Score { account_id: \"a-1\", amount: 2000 }) is answered before a call step checks its arguments"
    );

    let failed = failure(base().call(|score: &Score| score.account_id == "a-2"));
    assert_eq!(
        failed.reason(),
        "Call: no unmatched pending call to FraudCheck.score passes the check; pending: [Score { account_id: \"a-1\", amount: 2000 }]"
    );

    let failed = failure(
        base()
            .call::<Score>(|_| true)
            .succeed_as::<Score>("x", Scored { risk: 1.into() }),
    );
    assert_eq!(
        failed.reason(),
        "Answer: no pending call is named \"x\"; named: none"
    );

    let failed = failure(
        base()
            .call::<Score>(|_| true)
            .returned::<Score>(Scored { risk: 1.into() }),
    );
    assert_eq!(
        failed.reason(),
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
                    amount: 2000.into(),
                    balance_after: 3000.into(),
                }],
            )
            .call::<Score>(|_| true)
            .die::<Score>("socket closed"),
    );
    assert_eq!(failed.step(), 5);
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy FraudScreening ← MoneyWithdrawn (Account/a-1#2) died: socket closed"
    );
}
