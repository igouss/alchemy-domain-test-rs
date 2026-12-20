//! Deciding a decision's command: it records on each instance it reads, replies and rejects,
//! decides on history and on what the story provides, and reads several under one name.

use super::{
    BalanceView, ClaimEvent, CurrentActor, Customer, CustomerEvent, NotOwner, PaidOut, PayOut,
    RefundMoney, RegisterCustomer, RegistrationRejection, Transfers, UsernameClaim, deposited,
    in_memory,
};
use crate::transfers::{Account, AccountEvent, Balance, InsufficientFunds, Transfer, transfer};
use alchemy_domain_test::projection::{Projection, Projects};
use alchemy_domain_test::stream::{Stream, StreamWrites};
use alchemy_domain_test::{Aggregate, Defect, Fold, InMemory, Message, Model, Story, story};

#[test]
#[story]
fn a_decisions_command_records_on_each_instance_replies_and_rejects() {
    let (a, b) = (Account::at("a"), Account::at("b"));
    Story::new()
        .given(&a, [deposited(100)])
        .when(transfer(30))
        .replied(Balance { balance: 70 })
        .then(&a, [AccountEvent::TransferSent { to: "b", amount: 30 }])
        .then(&b, [AccountEvent::TransferReceived { from: "a", amount: 30 }])
        .state(&b, Balance { balance: 30 })
        .view(BalanceView, "b", Transfers { balance: 30, transfers: 1 })
        .when(transfer(500))
        .rejected(InsufficientFunds { balance: 70 })
        .then_nothing(&a)
        .then_nothing(&b)
        .check_on(&in_memory());
}

#[test]
#[story]
fn history_on_one_instance_decides_a_command_about_another() {
    Story::new()
        .given(UsernameClaim::at("sam"), [ClaimEvent::UsernameClaimed { customer: "c-1" }])
        .when(RegisterCustomer { customer: "c-2", name: "Alex", username: "sam" })
        .rejected(RegistrationRejection::UsernameTaken)
        .then_nothing(Customer::at("c-2"))
        .when(RegisterCustomer { customer: "c-2", name: "Alex", username: "alex" })
        .then(
            Customer::at("c-2"),
            [CustomerEvent::CustomerRegistered { name: "Alex", username: "alex" }],
        )
        .then(UsernameClaim::at("alex"), [ClaimEvent::UsernameClaimed { customer: "c-2" }])
        .check_on(&in_memory());
}

/// Upstream: Decision.test.ts "a registered customer can't register again"
#[test]
#[story]
fn a_registered_customer_cannot_register_again_and_claims_no_other_username() {
    Story::new()
        .given(
            Customer::at("c-1"),
            [CustomerEvent::CustomerRegistered { name: "Sam", username: "sam" }],
        )
        .when(RegisterCustomer { customer: "c-1", name: "Sam", username: "sam2" })
        .rejected(RegistrationRejection::AlreadyRegistered)
        .then_nothing(UsernameClaim::at("sam2"))
        .then_nothing(Customer::at("c-1"))
        .check_on(&in_memory());
}

#[test]
#[story]
fn a_decisions_decide_reads_what_the_story_provides() {
    let refund = || RefundMoney { from: "a", to: "b", amount: 10 };
    Story::new()
        .given(Account::at("a"), [deposited(100)])
        .provide(CurrentActor { account: "b" })
        .when(refund())
        .rejected(NotOwner)
        .provide(CurrentActor { account: "a" })
        .when(refund())
        .then(Account::at("a"), [AccountEvent::TransferSent { to: "b", amount: 10 }])
        .then(Account::at("b"), [AccountEvent::TransferReceived { from: "a", amount: 10 }])
        .check_on(&in_memory());
}

#[test]
#[story]
fn reads_several_instances_under_one_name_and_commits_them_in_order() {
    let a = Account::at("a");
    Story::new()
        .given(&a, [deposited(100)])
        .when(PayOut { from: "a", to: vec!["b", "c"], amount: 20 })
        .replied(PaidOut { balance: 60, paid: vec![20, 20] })
        .then(
            &a,
            [
                AccountEvent::TransferSent { to: "b", amount: 20 },
                AccountEvent::TransferSent { to: "c", amount: 20 },
            ],
        )
        .then(Account::at("b"), [AccountEvent::TransferReceived { from: "a", amount: 20 }])
        .then(Account::at("c"), [AccountEvent::TransferReceived { from: "a", amount: 20 }])
        .when(PayOut { from: "a", to: vec!["b", "c", "d"], amount: 30 })
        .rejected(InsufficientFunds { balance: 60 })
        .then_nothing(&a)
        .check_on(&in_memory());
}

#[test]
#[story]
fn a_rejection_no_step_asserts_fails_the_story() {
    let failure = Story::new().when(transfer(1)).outcome_on(&in_memory()).unwrap_err();
    assert_eq!(
        failure.reason(),
        "the command was rejected with InsufficientFunds, which no step asserts"
    );
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum LedgerEvent {
    Moved { amount: i64 },
}

#[derive(Debug, Stream)]
#[stream(event = LedgerEvent)]
pub(super) struct Ledger;

/// A line on an account's ledger for each transfer it sends or receives.
#[derive(Projection)]
#[projection(sources(Account), writes(Ledger))]
pub(super) struct Ledgers;

impl Projects<Account> for Ledgers {
    fn project(
        &mut self,
        input: &Fold<'_, Account>,
        writes: &mut StreamWrites,
    ) -> Result<(), Defect> {
        let amount = match input.event {
            AccountEvent::Deposited { .. } => return Ok(()),
            AccountEvent::TransferSent { amount, .. } => -amount,
            AccountEvent::TransferReceived { amount, .. } => *amount,
        };
        writes.append(Ledger, LedgerEvent::Moved { amount });
        Ok(())
    }
}

#[test]
#[story]
fn a_projection_follows_what_a_decision_records() {
    let model = Model::builder("Ledgers")
        .aggregate(Account)
        .decision(Transfer)
        .projection(|_| Ledgers)
        .stream(Ledger)
        .build()
        .unwrap();
    Story::new()
        .given(Account::at("a"), [deposited(100)])
        .when(transfer(30))
        .then(Account::at("a"), [AccountEvent::TransferSent { to: "b", amount: 30 }])
        .then(Account::at("b"), [AccountEvent::TransferReceived { from: "a", amount: 30 }])
        .streamed(Ledger, "a", [LedgerEvent::Moved { amount: -30 }])
        .streamed(Ledger, "b", [LedgerEvent::Moved { amount: 30 }])
        .check_on(&InMemory::new(model));
}

#[test]
#[story]
fn a_decision_that_records_nothing_accepts_its_command() {
    Story::new()
        .when(PayOut { from: "a", to: vec![], amount: 5 })
        .replied(PaidOut { balance: 0, paid: vec![] })
        .then_nothing(Account::at("a"))
        .check_on(&in_memory());
}
