use crate::todos::{AddTodo, CompleteTodo, RemoveTodo, TodoById, TodoCounts, TodoStore, Todos};
use alchemy_domain_test::driver::App;
use alchemy_domain_test::prelude::*;
use std::future::ready;
use std::time::Duration;

/// The service as one run of a story runs it: its store, and the clock it
/// reads. As an [`App`], it lists the commands it takes and the queries it
/// answers: each has its impl beside it, in [`todos`](crate::todos).
#[derive(Debug)]
pub struct TodoApp<T> {
    pub store: T,
    pub now: Timestamp,
}

/// When the service's clock starts: 2026-01-01T00:00:00Z, as a model's does.
pub const START: Timestamp = Timestamp::from_millis(1_767_225_600_000);

impl<T: TodoStore + 'static> App for TodoApp<T> {
    type Config = ();
    type Commands = (AddTodo, CompleteTodo, RemoveTodo);
    type Queries = (TodoById, Todos, TodoCounts);

    fn start((): &()) -> impl Future<Output = Result<TodoApp<T>, Defect>> {
        ready(Ok(TodoApp { store: T::default(), now: START }))
    }

    fn set_clock(&mut self, at: Timestamp) -> impl Future<Output = Result<(), Defect>> {
        ready(if at < self.now {
            Err(Defect::new(format!(
                "the clock only moves forward, not from {} to {}",
                self.now, at
            )))
        } else {
            self.now = at;
            Ok(())
        })
    }

    fn advance(&mut self, by: Duration) -> impl Future<Output = Result<(), Defect>> {
        self.now = self.now + by;
        ready(Ok(()))
    }
}
