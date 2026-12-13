use super::NoSuchTodo;
use crate::TodoApp;
use alchemy_domain_test::driver::Sends;
use alchemy_domain_test::model::Services;
use alchemy_domain_test::{Command, Exit, Message};
use std::future::ready;

/// Remove a todo, open or done.
#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = NoSuchTodo)]
pub struct RemoveTodo {
    /// The todo to remove, by id.
    pub id: String,
}

impl Sends<RemoveTodo> for TodoApp {
    fn send(
        &mut self,
        remove: RemoveTodo,
        _: &Services,
    ) -> impl Future<Output = Exit<(), NoSuchTodo>> {
        ready(match self.store.delete(&remove.id) {
            Some(_) => Exit::Success(()),
            None => Exit::Failure(NoSuchTodo { id: remove.id }),
        })
    }
}
