//! A decision's command cannot be scheduled, as upstream's decision client
//! dies.

use super::{Account, Deposit, Transfer, deposited, transfer};
use alchemy_domain_test::prelude::*;
use std::time::Duration;

/// Schedules a transfer an hour after every deposit: a decision's command,
/// which cannot be scheduled.
#[derive(Default)]
pub struct Later;

impl Policy for Later {
    const NAME: &'static str = "Later";
    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Account>();
    }
}

impl Reacts<Account> for Later {
    async fn react(&self, cx: Effects, _: Trigger<Account>) {
        cx.schedule(transfer(1), Duration::from_hours(1)).await;
    }
}

#[test]
fn a_decisions_command_cannot_be_scheduled() {
    let model = Model::builder("Scheduling")
        .aggregate::<Account>()
        .decision::<Transfer>()
        .policy::<Later>()
        .build()
        .unwrap();
    let failed = Story::new(model)
        .scenario()
        .when(Deposit {
            account: "a".into(),
            amount: 1,
        })
        .then(&Account::at("a"), [deposited(1)])
        .outcome()
        .expect_err("the policy dies");
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy Later ← Deposited (Account/a#1) died: TransferMoney cannot be scheduled"
    );
    // Nor can a command nothing in the model decides.
    let model = Model::builder("Undecided")
        .aggregate::<Account>()
        .policy::<Later>()
        .build()
        .unwrap();
    let failed = Story::new(model)
        .scenario()
        .when(Deposit {
            account: "a".into(),
            amount: 1,
        })
        .then(&Account::at("a"), [deposited(1)])
        .outcome()
        .expect_err("the policy dies");
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy Later ← Deposited (Account/a#1) died: nothing in the model Undecided decides TransferMoney: list it in its aggregate's commands, or host the decision of it"
    );
}
