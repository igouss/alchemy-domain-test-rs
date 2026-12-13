//! A view that guards its reads, registered without what judges them.
use alchemy_domain_test::{Folds, Model, View};
use bank_domain::{Account, CurrentActor, NotOwner};

#[derive(Debug, View)]
#[view(sources(Account), context = CurrentActor, rejection = NotOwner)]
struct Balances;

impl Folds<Account> for Balances {}

fn main() {
    let _ = Model::builder("Bank").aggregate(Account).view(Balances);
}
