use super::{NoSuchTodo, Todo, TodoStore};
use crate::TodoApp;
use alchemy_domain_test::driver::Asks;
use alchemy_domain_test::model::Services;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::PageOptions;
use std::future::ready;

/// One todo, by its id.
#[derive(Debug)]
pub struct TodoById;

impl Query for TodoById {
    const NAME: &'static str = "TodoById";
    type Input = String;
    type Output = Todo;
    type Rejection = NoSuchTodo;
}

impl<T: TodoStore + 'static> Asks<TodoById> for TodoApp<T> {
    fn ask(
        &mut self,
        id: String,
        _: &PageOptions,
        _: &Services,
    ) -> impl Future<Output = Exit<Todo, NoSuchTodo>> {
        ready(match self.store.get(&id) {
            Some(todo) => Exit::Success(todo),
            None => Exit::Failure(NoSuchTodo { id }),
        })
    }
}
