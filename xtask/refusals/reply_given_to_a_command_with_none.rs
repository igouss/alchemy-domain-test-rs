//! An aggregate that gives a reply to a command that declares none.
use alchemy_domain_test::prelude::*;
use std::convert::Infallible;

#[derive(Clone, Debug, PartialEq, Message)]
enum Added {
    By(i64),
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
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

impl Replies<Add> for Counter {
    fn reply(_: &i64, _: &Add) {}
}

fn main() {}
