//! A host that enforces invariants answers a command that would break one
//! with a defect, and commits nothing of it, whoever sends it.

use super::{Balance, MoveMoney, PlaceOrder, Purse, purses, spend};
use alchemy_domain_test::host::{Host, SendError, block_on};
use alchemy_domain_test::prelude::*;
use std::time::Duration;

fn host(enforced: bool) -> Host {
    let builder = Host::builder(purses());
    let builder = if enforced {
        builder.enforce_invariants()
    } else {
        builder
    };
    builder.build().expect("the host builds")
}

fn fill(host: &Host, purse: &str, amount: i64) {
    host.send(super::Fill {
        purse: purse.to_string(),
        amount,
    })
    .expect("a fill commits");
}

#[test]
fn without_the_option_a_send_may_break_an_invariant() {
    let host = host(false);
    host.send(spend("p-1", 5)).expect("nothing holds it");
    assert_eq!(host.state(&Purse::at("p-1")), Balance { balance: -5 });
}

#[test]
fn a_send_that_would_break_one_is_a_defect_and_commits_nothing() {
    let host = host(true);
    fill(&host, "p-1", 10);
    let Err(SendError::Defect(defect)) = host.send(spend("p-1", 30)) else {
        panic!("the send is refused with a defect");
    };
    assert_eq!(
        defect.message(),
        "Spend would leave Purse/p-1 breaking its invariant 'NeverNegative'"
    );
    block_on(host.settle()).expect("the host settles");
    let purse = Purse::at("p-1");
    assert_eq!(host.version(&purse), 1);
    assert_eq!(host.state(&purse), Balance { balance: 10 });
    assert_eq!(host.commits().len(), 1);
    // What keeps them still commits.
    host.send(spend("p-1", 10)).expect("the purse holds 10");
    assert_eq!(host.state(&purse), Balance { balance: 0 });
}

#[test]
fn a_decision_that_would_break_one_commits_on_no_instance() {
    let host = host(true);
    fill(&host, "b", 10);
    let sent = host.send(MoveMoney {
        from: "b".to_string(),
        to: "a".to_string(),
        amount: 30,
    });
    let Err(SendError::Defect(defect)) = sent else {
        panic!("the decision is refused with a defect");
    };
    assert_eq!(
        defect.message(),
        "MoveMoney would leave Purse/b breaking its invariant 'NeverNegative'"
    );
    // `Purse/a`, which commits first and would keep its invariant, has nothing either.
    assert_eq!(host.version(&Purse::at("a")), 0);
    assert_eq!(host.version(&Purse::at("b")), 1);
    host.send(MoveMoney {
        from: "b".to_string(),
        to: "a".to_string(),
        amount: 4,
    })
    .expect("b holds 10");
    assert_eq!(host.state(&Purse::at("a")), Balance { balance: 4 });
    assert_eq!(host.state(&Purse::at("b")), Balance { balance: 6 });
}

#[test]
fn a_command_a_policy_sends_dies_with_the_defect() {
    let host = host(true);
    fill(&host, "p-1", 10);
    host.send(PlaceOrder {
        order: "o-1".to_string(),
        purse: "p-1".to_string(),
        price: 30,
    })
    .expect("the order is placed");
    block_on(host.settle()).expect("the host settles");
    let failures: Vec<String> = host.failures().iter().map(ToString::to_string).collect();
    assert_eq!(
        failures,
        [
            "policy Billing ← OrderPlaced (Order/o-1#1) died: Spend would leave Purse/p-1 breaking its invariant 'NeverNegative'"
        ]
    );
    assert_eq!(host.version(&Purse::at("p-1")), 1);
}

#[test]
fn a_scheduled_command_dies_with_the_defect() {
    let host = host(true);
    fill(&host, "p-1", 10);
    host.schedule(spend("p-1", 30), Duration::from_secs(60))
        .expect("the spend is scheduled");
    host.advance(Duration::from_secs(60));
    block_on(host.settle()).expect("the host settles");
    let failures: Vec<String> = host.failures().iter().map(ToString::to_string).collect();
    assert_eq!(
        failures,
        [
            "scheduled Spend (Purse/p-1) as host:2 died: Spend would leave Purse/p-1 breaking its invariant 'NeverNegative'"
        ]
    );
    assert_eq!(host.version(&Purse::at("p-1")), 1);
}
