//! A view that lists more sources than its `Sources` tuple holds.
use alchemy_domain_test::prelude::*;
use bank_domain::Account;

#[derive(Debug, View)]
#[view(sources(
    Account, Account, Account, Account, Account, Account, Account, Account, Account, Account,
    Account, Account, Account
))]
struct Movements;

fn main() {}
