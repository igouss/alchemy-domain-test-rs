use alchemy_domain_test::prelude::*;

/// How many todos are open, and how many done.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Counts {
    pub open: i64,
    pub done: i64,
}
