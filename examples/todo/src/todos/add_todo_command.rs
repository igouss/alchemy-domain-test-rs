use super::{Todo, TodoStore};
use crate::TodoApp;
use alchemy_domain_test::prelude::*;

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

/// Add it, open, at the service's time: the todo added.
pub fn add_todo<T: TodoStore>(app: &mut TodoApp<T>, add: AddTodo) -> Exit<Todo, AddRejection> {
    if add.title.is_empty() {
        return Exit::Failure(AddRejection::EmptyTitle);
    }
    if app.store.get(&add.id).is_some() {
        return Exit::Failure(AddRejection::AlreadyAdded);
    }
    let todo = Todo {
        id: add.id,
        title: add.title,
        done: false,
        added: app.now,
    };
    app.store.put(todo.clone());
    Exit::Success(todo)
}
