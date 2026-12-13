use super::{NoSuchTodo, Todo};
use crate::TodoApp;
use alchemy_domain_test::Exit;
use alchemy_domain_test::driver::Asks;
use alchemy_domain_test::model::Services;
use alchemy_domain_test::query::{PageOptions, Query};
use std::future::ready;

/// One todo, by its id.
#[derive(Debug, Query)]
#[query(input = String, output = Todo, rejection = NoSuchTodo)]
pub struct TodoById;

impl Asks<TodoById> for TodoApp {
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
