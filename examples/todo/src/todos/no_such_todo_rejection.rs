use alchemy_domain_test::prelude::*;

/// There is no todo of this id.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct NoSuchTodo {
    /// The id asked for, which no todo has.
    pub id: String,
}
