//! A transparent message with two fields, which it cannot be written as.
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message)]
#[message(transparent)]
struct Transfer(u32, u32);

fn main() {}
