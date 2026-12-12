//! A saga whose attribute writes out the default rejection.
use alchemy_domain_test::prelude::*;

#[derive(Debug, Saga)]
#[saga(input = String, rejection = Never)]
struct Settle;

fn main() {}
