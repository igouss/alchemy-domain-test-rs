use alchemy_domain_test::{Message, RequestContext, Str, Symbolic};

/// Who sends a command: what a session middleware would provide (upstream's
/// `CurrentActor`), and what every command a customer or an agent sends
/// declares. Events that need an audit trail record it as `by`.
#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub enum CurrentActor {
    /// A customer, by their id: they act on the accounts they own only.
    Customer(Str),
    /// A support agent, by their id (`support-7`).
    Agent(Str),
    /// The bank acting on its own account, under a name (`FraudReview`).
    System(Str),
}

impl RequestContext for CurrentActor {}
