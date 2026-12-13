//! A policy whose sources list one it reacts to and one it does not.
use alchemy_domain_test::view::Emitted;
use alchemy_domain_test::{Effects, Model, Policy, Reacts, Trigger};
use bank_domain::{Account, LargeMovements};

#[derive(Debug, Policy)]
#[policy(sources(Account, Emitted<LargeMovements>))]
struct Watch;

impl Reacts<Account> for Watch {
    async fn react(&self, _: Effects, _: Trigger<Account>) {}
}

fn main() {
    let _ = Model::builder("Bank").aggregate(Account).view(LargeMovements).policy(|_| Watch);
}
