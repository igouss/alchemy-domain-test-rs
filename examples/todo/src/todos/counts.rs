use alchemy_domain_test::prelude::*;

/// How many todos are open, and how many done.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Counts {
    /// How many todos are not done yet.
    pub open: i64,
    /// How many todos are done.
    pub done: i64,
}
