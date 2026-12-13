//! A host that enforces invariants answers a command that would break one
//! with a defect, and commits nothing of it, whoever sends it.

use super::{Balance, MoveMoney, PlaceOrder, Purse, PurseEvent, Spend, purses};
use alchemy_domain_test::host::{Host, HostError, block_on};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Handles, Invariant, Message, Model, rule, story,
};
use std::convert::Infallible;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

fn host(enforced: bool) -> Host {
    let builder = Host::builder(purses());
    let builder = if enforced { builder.enforce_invariants() } else { builder };
    builder.build().expect("the host builds")
}

fn fill(host: &Host, purse: &str, amount: i64) {
    host.send(super::Fill { purse: purse.to_string(), amount }).expect("a fill commits");
}

#[test]
#[story]
fn without_the_option_a_send_may_break_an_invariant() {
    let host = host(false);
    host.send(Spend { purse: "p-1", amount: 5 }).expect("nothing holds it");
    assert_eq!(host.state(&Purse::at("p-1")).unwrap(), Balance { balance: -5 });
}

#[test]
#[story]
fn a_send_that_would_break_one_is_a_defect_and_commits_nothing() {
    let host = host(true);
    fill(&host, "p-1", 10);
    let Err(HostError::Defect(defect)) = host.send(Spend { purse: "p-1", amount: 30 }) else {
        panic!("the send is refused with a defect");
    };
    assert_eq!(
        defect.message(),
        "Spend would leave Purse/p-1 breaking its invariant 'NeverNegative'"
    );
    block_on(host.settle()).expect("the host settles");
    let purse = Purse::at("p-1");
    assert_eq!(host.version(&purse).unwrap(), 1);
    assert_eq!(host.state(&purse).unwrap(), Balance { balance: 10 });
    assert_eq!(host.commits().len(), 1);
    // What keeps them still commits.
    host.send(Spend { purse: "p-1", amount: 10 }).expect("the purse holds 10");
    assert_eq!(host.state(&purse).unwrap(), Balance { balance: 0 });
}

#[test]
#[story]
fn a_decision_that_would_break_one_commits_on_no_instance() {
    let host = host(true);
    fill(&host, "b", 10);
    let sent = host.send(MoveMoney { from: "b", to: "a", amount: 30 });
    let Err(HostError::Defect(defect)) = sent else {
        panic!("the decision is refused with a defect");
    };
    assert_eq!(
        defect.message(),
        "MoveMoney would leave Purse/b breaking its invariant 'NeverNegative'"
    );
    // `Purse/a`, which commits first and would keep its invariant, has nothing either.
    assert_eq!(host.version(&Purse::at("a")).unwrap(), 0);
    assert_eq!(host.version(&Purse::at("b")).unwrap(), 1);
    host.send(MoveMoney { from: "b", to: "a", amount: 4 }).expect("b holds 10");
    assert_eq!(host.state(&Purse::at("a")).unwrap(), Balance { balance: 4 });
    assert_eq!(host.state(&Purse::at("b")).unwrap(), Balance { balance: 6 });
}

#[test]
#[story]
fn a_command_a_policy_sends_dies_with_the_defect() {
    let host = host(true);
    fill(&host, "p-1", 10);
    host.send(PlaceOrder { order: "o-1", purse: "p-1", price: 30 }).expect("the order is placed");
    block_on(host.settle()).expect("the host settles");
    let failures: Vec<String> = host.failures().iter().map(ToString::to_string).collect();
    assert_eq!(
        failures,
        [
            "policy Billing ← OrderPlaced (Order/o-1#1) died: Spend would leave Purse/p-1 breaking its invariant 'NeverNegative'"
        ]
    );
    assert_eq!(host.version(&Purse::at("p-1")).unwrap(), 1);
}

#[test]
#[story]
fn a_scheduled_command_dies_with_the_defect() {
    let host = host(true);
    fill(&host, "p-1", 10);
    host.schedule(Spend { purse: "p-1", amount: 30 }, Duration::from_secs(60))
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
    assert_eq!(host.version(&Purse::at("p-1")).unwrap(), 1);
}

static FOLDS: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug, Block)]
pub(super) struct Tally;

impl Aggregate for Tally {
    type State = Balance;
    type Event = PurseEvent;
    type Commands = Tick;
    fn evolve(tally: Balance, _: &PurseEvent, _: &Envelope<'_>) -> Balance {
        FOLDS.fetch_add(1, Ordering::SeqCst);
        Balance { balance: tally.balance + 1 }
    }
    fn invariants() -> Vec<Invariant<Balance>> {
        vec![Invariant::new("NeverNegative", rule!(|tally| tally.balance >= 0))]
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct Tick {
    pub tally: String,
}

impl Handles<Tick> for Tally {
    fn target(command: &Tick) -> String {
        command.tally.clone()
    }
    fn decide(_: &Balance, _: &Tick, _: &Cx<'_>) -> Result<Vec<PurseEvent>, Infallible> {
        Ok(vec![PurseEvent::Filled { amount: 1 }])
    }
    fn reply(_: &Balance, _: &Tick) {}
}

fn folds_of_one_send(host: &Host) -> usize {
    let before = FOLDS.load(Ordering::SeqCst);
    host.send(Tick { tally: "t-1".into() }).expect("the tick commits");
    FOLDS.load(Ordering::SeqCst) - before
}

#[test]
fn with_the_option_evolve_runs_twice_for_each_command() {
    let tallies = || {
        Model::builder("Tallies").aggregate(Tally).build().expect("the tallies are well defined")
    };
    let plain = Host::builder(tallies()).build().expect("the host builds");
    assert_eq!(folds_of_one_send(&plain), 1);
    let enforcing = Host::builder(tallies()).enforce_invariants().build().expect("the host builds");
    assert_eq!(folds_of_one_send(&enforcing), 2);
}
