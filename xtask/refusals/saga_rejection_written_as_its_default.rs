//! A saga whose attribute writes out the default rejection.
use std::convert::Infallible;
use alchemy_domain_test::saga::Saga;

#[derive(Debug, Saga)]
#[saga(input = String, rejection = Infallible)]
struct Settle;

fn main() {}
