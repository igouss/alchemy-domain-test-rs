use super::{NoSuchTodo, Todo, TodoStore};
use crate::TodoApp;
use alchemy_domain_test::driver::Sends;
use alchemy_domain_test::model::Services;
use alchemy_domain_test::prelude::*;
use std::future::ready;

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

impl<T: TodoStore + 'static> Sends<CompleteTodo> for TodoApp<T> {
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
