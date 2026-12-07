use super::{NoSuchTodo, TodoStore};
use crate::TodoApp;
use alchemy_domain_test::driver::Sends;
use alchemy_domain_test::model::Services;
use alchemy_domain_test::prelude::*;
use std::future::ready;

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

impl<T: TodoStore + 'static> Sends<RemoveTodo> for TodoApp<T> {
    fn send(
        &mut self,
        remove: RemoveTodo,
        _: &Services,
    ) -> impl Future<Output = Exit<(), NoSuchTodo>> {
        ready(match self.store.delete(&remove.id) {
            Some(_) => Exit::Success(()),
            None => Exit::Failure(NoSuchTodo { id: remove.id }),
        })
    }
}
