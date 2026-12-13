use alchemy_domain_test::{Message, RequestContext, Str};

/// Who sends a command: what a session middleware would provide. Each
/// bounded context declares the context its handlers read; the server's
/// middleware provides this one to the people model.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum CurrentActor {
    /// A customer, by their id: they set their own address only.
    Customer(Str),
    /// The service acting on its own, for no customer.
    System,
}

impl RequestContext for CurrentActor {}
