//! A command whose attribute writes out the default reply.
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(reply = ())]
struct Close;

fn main() {}
