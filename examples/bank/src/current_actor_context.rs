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
    /// Who sends a command: the actor provided with it (`cx.get()` in
    /// `decide`, `step.get()` in a transition), or, with none, the bank's own code.
    #[must_use]
    pub fn of(provided: Option<&CurrentActor>) -> CurrentActor {
        provided.cloned().unwrap_or_else(|| CurrentActor::System("bank".into()))
    }
}
