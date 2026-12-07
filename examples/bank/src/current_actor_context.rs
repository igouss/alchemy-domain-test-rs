use alchemy_domain_test::prelude::*;

/// Who sends a command: what a session middleware would provide (upstream's
/// `Actor`). Events that need an audit trail record it as `by`.
#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub enum CurrentActor {
    Customer(Str),
    /// A support agent, by their id (`support-7`).
    Agent(Str),
    /// The bank acting on its own account, under a name (`FraudReview`).
    System(Str),
}

impl CurrentActor {
    /// Who sends the command `cx` decides: the actor provided with it, or,
    /// with none, the bank's own code.
    #[must_use]
    pub fn of(cx: &Cx<'_>) -> CurrentActor {
        cx.get::<CurrentActor>().cloned().unwrap_or_else(|| CurrentActor::System("bank".into()))
    }
}
