use alchemy_domain_test::prelude::*;

/// Who sends a command: what a session middleware would provide.
#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub enum CurrentActor {
    Customer(Str),
    System,
}
