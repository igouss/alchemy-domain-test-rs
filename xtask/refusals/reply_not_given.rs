//! A command with a reply, decided by an aggregate that does not give it.
use alchemy_domain_test::prelude::*;
use std::convert::Infallible;

#[derive(Clone, Debug, PartialEq, Message)]
enum Added {
    By(i64),
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(reply = i64)]
struct Add;

#[derive(Debug, Block)]
struct Counter;

impl Aggregate for Counter {
    type State = i64;
    type Event = Added;
    type Commands = Add;
    fn evolve(total: i64, Added::By(by): &Added, _: &Envelope<'_>) -> i64 {
        total + by
    }
}

impl Handles<Add> for Counter {
    fn target(_: &Add) -> String {
        "c-1".into()
    }
    fn decide(_: &i64, _: &Add, _: &Cx<'_>) -> Result<Vec<Added>, Infallible> {
        Ok(vec![Added::By(1)])
    }
}

fn main() {}
