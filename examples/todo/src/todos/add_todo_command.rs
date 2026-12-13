use super::Todo;
use crate::TodoApp;
use alchemy_domain_test::driver::Sends;
use alchemy_domain_test::model::Services;
use alchemy_domain_test::{Command, Exit, Message};
use std::future::ready;

/// Add a todo, under an id of the caller's.
#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = AddRejection, reply = Todo)]
pub struct AddTodo {
    /// The id the caller picks for the todo.
    pub id: String,
    /// What is to be done: it must not be empty.
    pub title: String,
}

/// Why a todo was not added.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum AddRejection {
    /// A todo of that id is kept already.
    AlreadyAdded,
    /// The title is empty.
    EmptyTitle,
}

impl Sends<AddTodo> for TodoApp {
    /// Add it, open, at the service's time: the todo added.
    fn send(
        &mut self,
        add: AddTodo,
        _: &Services,
    ) -> impl Future<Output = Exit<Todo, AddRejection>> {
        ready(if add.title.is_empty() {
            Exit::Failure(AddRejection::EmptyTitle)
        } else if self.store.get(&add.id).is_some() {
            Exit::Failure(AddRejection::AlreadyAdded)
        } else {
            let todo = Todo { id: add.id, title: add.title, done: false, added: self.now };
            self.store.put(todo.clone());
            Exit::Success(todo)
        })
    }
}
