//! A paged query registered as one that answers one result.
use alchemy_domain_test::prelude::*;
use bank_domain::{Account, AccountMovements, LedgerMovements};

fn main() {
    let _ = Model::builder("Bank")
        .aggregate(Account)
        .query(AccountMovements, |resources| LedgerMovements { store: resources.shared() });
}
