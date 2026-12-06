use super::{NoSuchTodo, Todo, TodoStore};
use crate::TodoApp;
use alchemy_domain_test::prelude::*;

/// One todo, by its id.
#[derive(Debug)]
pub struct TodoById;

impl Query for TodoById {
    const NAME: &'static str = "TodoById";
    type Input = String;
    type Output = Todo;
    type Rejection = NoSuchTodo;
}

/// The todo of this id.
pub fn todo_by_id<T: TodoStore>(app: &TodoApp<T>, id: &str) -> Exit<Todo, NoSuchTodo> {
    match app.store.get(id) {
        Some(todo) => Exit::Success(todo),
        None => Exit::Failure(NoSuchTodo { id: id.to_string() }),
    }
}
