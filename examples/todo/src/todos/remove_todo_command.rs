use super::{NoSuchTodo, TodoStore};
use crate::TodoApp;
use alchemy_domain_test::prelude::*;

/// Remove a todo, open or done.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct RemoveTodo {
    pub id: String,
}

impl Command for RemoveTodo {
    const NAME: &'static str = "RemoveTodo";
    type Rejection = NoSuchTodo;
    type Reply = ();
}

/// Remove it.
pub fn remove_todo<T: TodoStore>(
    app: &mut TodoApp<T>,
    remove: &RemoveTodo,
) -> Exit<(), NoSuchTodo> {
    match app.store.delete(&remove.id) {
        Some(_) => Exit::Success(()),
        None => Exit::Failure(NoSuchTodo {
            id: remove.id.clone(),
        }),
    }
}
