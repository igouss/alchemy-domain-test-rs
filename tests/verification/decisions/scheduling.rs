//! A decision's command cannot be scheduled, as upstream's decision client
//! dies.

use super::deposited;
use crate::transfers::{Account, Deposit, Transfer, transfer};
use alchemy_domain_test::{
    Aggregate, Effects, InMemory, Model, Policy, Reacts, Story, Trigger, story,
};
use std::time::Duration;

/// Schedules a transfer an hour after every deposit: a decision's command,
/// which cannot be scheduled.
#[derive(Policy)]
#[policy(sources(Account))]
pub(super) struct Later;

impl Reacts<Account> for Later {
    async fn react(&self, cx: Effects, _: Trigger<Account>) {
        cx.schedule(transfer(1), Duration::from_hours(1)).await;
    }
}

#[test]
#[story]
fn a_decisions_command_cannot_be_scheduled() {
    let model = Model::builder("Scheduling")
        .aggregate(Account)
        .decision(Transfer)
        .policy(|_| Later)
        .build()
        .unwrap();
    let failed = Story::new()
        .when(Deposit { account: "a", amount: 1 })
        .then(&Account::at("a"), [deposited(1)])
        .outcome_on(&InMemory::new(model))
        .expect_err("the policy dies");
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy Later ← Deposited (Account/a#1) died: TransferMoney cannot be scheduled"
    );
    // Nor can a command nothing in the model decides.
    let model = Model::builder("Undecided").aggregate(Account).policy(|_| Later).build().unwrap();
    let failed = Story::new()
        .when(Deposit { account: "a", amount: 1 })
        .then(&Account::at("a"), [deposited(1)])
        .outcome_on(&InMemory::new(model))
        .expect_err("the policy dies");
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy Later ← Deposited (Account/a#1) died: nothing in the model Undecided decides TransferMoney: list it in its aggregate's commands, or host the decision of it"
    );
}
