//! Deciding a decision's command: it records on each instance it reads,
//! replies and rejects, decides on history and on what the story provides,
//! and reads several instances under one name.

use super::{
    Account, Balance, BalanceView, ClaimEvent, CurrentActor, Customer, CustomerEvent,
    InsufficientFunds, NotOwner, PaidOut, PayOut, RefundMoney, RegisterCustomer,
    RegistrationRejection, Transfers, UsernameClaim, deposited, received, sent, story, transfer,
};
use alchemy_domain_test::prelude::*;

#[test]
fn a_decisions_command_records_on_each_instance_replies_and_rejects() {
    let (a, b) = (Account::at("a"), Account::at("b"));
    story()
        .scenario()
        .given(&a, [deposited(100)])
        .when(transfer(30))
        .replied(Balance { balance: 70 })
        .then(&a, [sent("b", 30)])
        .then(&b, [received("a", 30)])
        .state(&b, Balance { balance: 30 })
        .view::<BalanceView>(
            "b",
            Transfers {
                balance: 30,
                transfers: 1,
            },
        )
        .when(transfer(500))
        .rejected(InsufficientFunds { balance: 70 })
        .then_nothing(&a)
        .then_nothing(&b)
        .check();
}

#[test]
fn history_on_one_instance_decides_a_command_about_another() {
    let register = |username: &str| RegisterCustomer {
        customer: "c-2".into(),
        name: "Alex".into(),
        username: username.into(),
    };
    story()
        .scenario()
        .given(
            &UsernameClaim::at("sam"),
            [ClaimEvent::UsernameClaimed {
                customer: "c-1".into(),
            }],
        )
        .when(register("sam"))
        .rejected(RegistrationRejection::UsernameTaken)
        .then_nothing(&Customer::at("c-2"))
        .when(register("alex"))
        .then(
            &Customer::at("c-2"),
            [CustomerEvent::CustomerRegistered {
                name: "Alex".into(),
                username: "alex".into(),
            }],
        )
        .then(
            &UsernameClaim::at("alex"),
            [ClaimEvent::UsernameClaimed {
                customer: "c-2".into(),
            }],
        )
        .check();
}

#[test]
fn a_decisions_decide_reads_what_the_story_provides() {
    let refund = || RefundMoney {
        from: "a".into(),
        to: "b".into(),
        amount: 10,
    };
    story()
        .scenario()
        .given(&Account::at("a"), [deposited(100)])
        .when(refund())
        .rejected(NotOwner)
        .provide(CurrentActor {
            account: "a".into(),
        })
        .when(refund())
        .then(&Account::at("a"), [sent("b", 10)])
        .then(&Account::at("b"), [received("a", 10)])
        .check();
}

#[test]
fn reads_several_instances_under_one_name_and_commits_them_in_order() {
    let a = Account::at("a");
    story()
        .scenario()
        .given(&a, [deposited(100)])
        .when(PayOut {
            from: "a".into(),
            to: vec!["b".into(), "c".into()],
            amount: 20,
        })
        .replied(PaidOut {
            balance: 60,
            paid: vec![20, 20],
        })
        .then(&a, [sent("b", 20), sent("c", 20)])
        .then(&Account::at("b"), [received("a", 20)])
        .then(&Account::at("c"), [received("a", 20)])
        .when(PayOut {
            from: "a".into(),
            to: vec!["b".into(), "c".into(), "d".into()],
            amount: 30,
        })
        .rejected(InsufficientFunds { balance: 60 })
        .then_nothing(&a)
        .check();
}

#[test]
fn a_rejection_no_step_asserts_fails_the_story() {
    let failure = story().scenario().when(transfer(1)).outcome().unwrap_err();
    assert_eq!(
        failure.reason(),
        "the command was rejected with InsufficientFunds, which no step asserts"
    );
}
