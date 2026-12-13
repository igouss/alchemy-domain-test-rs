//! A decision of a command with a reply that does not give it.
use alchemy_domain_test::decision::{Decision, Slot};
use alchemy_domain_test::prelude::*;
use bank_domain::Account;
use std::convert::Infallible;

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(reply = u64)]
struct Touch {
    account: String,
}

#[derive(Debug)]
struct Touching;

impl Decision for Touching {
    type Command = Touch;
    type Reads = Slot<Account>;
    fn reads(touch: &Touch) -> String {
        touch.account.clone()
    }
    fn decide(_: &mut Slot<Account>, _: &Touch, _: &Cx<'_>) -> Result<(), Infallible> {
        Ok(())
    }
}

fn main() {}
