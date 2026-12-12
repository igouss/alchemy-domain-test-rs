//! A view whose attribute writes out the default context.
use alchemy_domain_test::prelude::*;
use bank_domain::Account;

#[derive(Debug, View)]
#[view(sources(Account), context = ())]
struct Movements;

impl Folds<Account> for Movements {}

fn main() {}
