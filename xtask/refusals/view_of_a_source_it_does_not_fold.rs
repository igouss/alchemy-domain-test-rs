//! A view whose sources list one it folds and one it does not.
use alchemy_domain_test::view::Emitted;
use alchemy_domain_test::{Folds, Model, View};
use bank_domain::{Account, LargeMovements};

#[derive(Debug, View)]
#[view(sources(Account, Emitted<LargeMovements>))]
struct Balances;

impl Folds<Account> for Balances {}

fn main() {
    let _ = Model::builder("Bank").aggregate(Account).view(LargeMovements).view(Balances);
}
