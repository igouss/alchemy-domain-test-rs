//! A stream whose attribute writes out the default rejection.
use alchemy_domain_test::prelude::*;
use bank_domain::CardEvent;

#[derive(Debug, Stream)]
#[stream(event = CardEvent, rejection = Never)]
struct Cards;

fn main() {}
