//! A decision that gives a reply to a command that declares none.
use alchemy_domain_test::decision::{Decision, DecisionReplies, Slot};
use alchemy_domain_test::prelude::*;
use bank_domain::Account;
use std::convert::Infallible;

#[derive(Clone, Debug, PartialEq, Message, Command)]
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

impl DecisionReplies for Touching {
    fn reply(_: &Slot<Account>, _: &Touch) {}
}

fn main() {}
