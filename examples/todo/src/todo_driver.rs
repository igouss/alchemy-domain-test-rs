use crate::{CountedTodoTable, TodoApp, TodoTable};
use alchemy_domain_test::driver::AppDriver;

/// The service as it ships, its todos in a [`TodoTable`], behind its
/// driver: each run of a story a fresh app over an empty store.
#[must_use]
pub fn todo_service() -> AppDriver<TodoApp<TodoTable>> {
    AppDriver::default()
}

/// The service over a [`CountedTodoTable`], which keeps its counts in
/// columns, and gets them wrong.
#[must_use]
pub fn counted_todo_service() -> AppDriver<TodoApp<CountedTodoTable>> {
    AppDriver::default()
}
