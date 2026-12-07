use super::{Todo, TodoStore};
use crate::TodoApp;
use alchemy_domain_test::driver::Sends;
use alchemy_domain_test::model::Services;
use alchemy_domain_test::prelude::*;
use std::future::ready;

/// Add a todo, under an id of the caller's.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct AddTodo {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum AddRejection {
    AlreadyAdded,
    EmptyTitle,
}

impl Command for AddTodo {
    const NAME: &'static str = "AddTodo";
    type Rejection = AddRejection;
    type Reply = Todo;
}

impl<T: TodoStore + 'static> Sends<AddTodo> for TodoApp<T> {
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
