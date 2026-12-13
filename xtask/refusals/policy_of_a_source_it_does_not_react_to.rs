//! A policy whose sources list one it does not react to.
use alchemy_domain_test::{Model, Policy};
use bank_domain::Account;

#[derive(Debug, Policy)]
#[policy(sources(Account))]
struct Watch;

fn main() {
    let _ = Model::builder("Bank").aggregate(Account).policy(|_| Watch);
}
