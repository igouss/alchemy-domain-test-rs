use alchemy_domain_test::prelude::*;

/// The caller may not read what they asked for, and why.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Forbidden {
    pub reason: Str,
}
