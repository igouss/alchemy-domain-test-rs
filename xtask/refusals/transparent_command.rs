//! A command written as its one field, which a printed story could not send back.
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[message(transparent)]
struct Deposit(u32);

fn main() {}
