use alchemy_domain_test::prelude::*;

/// Who sends a command: what a session middleware would provide. Each
/// bounded context declares the context its handlers read; the server's
/// middleware provides this one to the people model.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum CurrentActor {
    Customer(Str),
    System,
}

impl RequestContext for CurrentActor {}
