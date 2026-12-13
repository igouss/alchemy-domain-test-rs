//! A view whose sources list one it does not fold.
use alchemy_domain_test::prelude::*;
use bank_domain::Account;

#[derive(Debug, View)]
#[view(sources(Account))]
struct Balances;

fn main() {
    let _ = Model::builder("Bank").aggregate(Account).view(Balances);
}
