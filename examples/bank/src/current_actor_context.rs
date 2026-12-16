use alchemy_domain_test::{Message, RequestContext};

/// Who sends a command: what a session middleware would provide (upstream's
/// `CurrentActor`), and what every command a customer or an agent sends
/// declares. Events that need an audit trail record it as `by`.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum CurrentActor {
    /// A customer, by their id: they act on the accounts they own only.
    Customer(String),
    /// A support agent, by their id (`support-7`).
    Agent(String),
    /// The bank acting on its own account, under a name (`FraudReview`).
    System(String),
}

impl RequestContext for CurrentActor {}
