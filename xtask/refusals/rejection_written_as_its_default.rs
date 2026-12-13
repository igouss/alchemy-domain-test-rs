//! A stream whose attribute writes out the default rejection.
use std::convert::Infallible;
use alchemy_domain_test::stream::Stream;
use bank_domain::CardEvent;

#[derive(Debug, Stream)]
#[stream(event = CardEvent, rejection = Infallible)]
struct Cards;

fn main() {}
