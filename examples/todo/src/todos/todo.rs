use alchemy_domain_test::{Message, Timestamp};

/// A todo, as the service keeps it and answers it.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Todo {
    /// The id its caller gave it as they added it.
    pub id: String,
    /// What is to be done.
    pub title: String,
    /// Whether it was completed.
    pub done: bool,
    /// When it was added, by the service's clock.
    pub added: Timestamp,
}
