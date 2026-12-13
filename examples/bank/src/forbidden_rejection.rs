use alchemy_domain_test::{Message, Str};

/// The caller may not read what they asked for, and why.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Forbidden {
    /// Why, in words for the caller, such as `that is not your dashboard`.
    pub reason: Str,
}
