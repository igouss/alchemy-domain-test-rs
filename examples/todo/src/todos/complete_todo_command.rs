use super::{NoSuchTodo, Todo};
use crate::TodoApp;
use alchemy_domain_test::driver::Sends;
use alchemy_domain_test::model::Services;
use alchemy_domain_test::{Command, Exit, Message};
use std::future::ready;

/// Mark a todo done. Completing one that is done changes nothing.
#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = NoSuchTodo, reply = Todo)]
pub struct CompleteTodo {
    /// The todo to mark done, by id.
    pub id: String,
}

impl Sends<CompleteTodo> for TodoApp {
    fn send(
        &mut self,
        complete: CompleteTodo,
        _: &Services,
    ) -> impl Future<Output = Exit<Todo, NoSuchTodo>> {
        ready(match self.store.get(&complete.id) {
            Some(mut todo) => {
                todo.done = true;
                self.store.put(todo.clone());
                Exit::Success(todo)
            }
            None => Exit::Failure(NoSuchTodo { id: complete.id }),
        })
    }
}
