use alchemy_domain_test::prelude::*;

/// A todo, as the service keeps it and answers it.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Todo {
    pub id: String,
    pub title: String,
    pub done: bool,
    /// When it was added, by the service's clock.
    pub added: Timestamp,
}
