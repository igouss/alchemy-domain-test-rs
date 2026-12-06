use crate::todos::{
    AddTodo, CompleteTodo, RemoveTodo, TAKE, TodoById, TodoCounts, TodoStore, Todos, add_todo,
    complete_todo, remove_todo, todo_by_id, todo_counts, todos,
};
use crate::{CountedTodoTable, TodoApp, TodoTable};
use alchemy_domain_test::driver::HandlerDriver;
use alchemy_domain_test::prelude::*;

/// The service over the store `T`, behind a driver: each session a fresh
/// app over an empty store, its clock at [`START`](crate::START).
///
/// # Panics
/// Never: each command and query has one handler.
#[must_use]
pub fn todo_driver<T: TodoStore + 'static>() -> HandlerDriver<TodoApp<T>> {
    DriverBuilder::new(TodoApp::<T>::default)
        .command::<AddTodo>(|app, add, _| add_todo(app, add))
        .command::<CompleteTodo>(|app, complete, _| complete_todo(app, &complete))
        .command::<RemoveTodo>(|app, remove, _| remove_todo(app, &remove))
        .query::<TodoById>(|app, id, _| todo_by_id(app, &id))
        .paged_query::<Todos>(TAKE, |app, (), page, _| todos(app, page))
        .query::<TodoCounts>(|app, (), _| todo_counts(app))
        .clock(TodoApp::set_clock)
        .advance(|app, by| {
            app.now = app.now + by;
            Ok(())
        })
        .build()
        .expect("each command and query has one handler")
}

/// The service as it ships: its todos in a [`TodoTable`].
#[must_use]
pub fn todo_service() -> HandlerDriver<TodoApp<TodoTable>> {
    todo_driver::<TodoTable>()
}

/// The service over a [`CountedTodoTable`], which keeps its counts in
/// columns, and gets them wrong.
#[must_use]
pub fn counted_todo_service() -> HandlerDriver<TodoApp<CountedTodoTable>> {
    todo_driver::<CountedTodoTable>()
}
