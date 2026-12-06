use super::{NoSuchTodo, Todo, TodoStore};
use crate::TodoApp;
use alchemy_domain_test::prelude::*;

/// Mark a todo done. Completing one that is done changes nothing.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct CompleteTodo {
    pub id: String,
}

impl Command for CompleteTodo {
    const NAME: &'static str = "CompleteTodo";
    type Rejection = NoSuchTodo;
    type Reply = Todo;
}

/// Complete it: the todo, done.
pub fn complete_todo<T: TodoStore>(
    app: &mut TodoApp<T>,
    complete: &CompleteTodo,
) -> Exit<Todo, NoSuchTodo> {
    let Some(mut todo) = app.store.get(&complete.id) else {
        return Exit::Failure(NoSuchTodo {
            id: complete.id.clone(),
        });
    };
    todo.done = true;
    app.store.put(todo.clone());
    Exit::Success(todo)
}
