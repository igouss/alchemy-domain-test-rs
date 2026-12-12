//! A todo list kept in a table: a service that is not event-sourced (no
//! aggregate, no event, no projection), declared by its commands and
//! queries with `alchemy-domain-test`'s traits, and driven through its own
//! ports as an [`App`](alchemy_domain_test::driver::App): the stories and
//! verifications of it run on its [`AppDriver`](alchemy_domain_test::driver::AppDriver).
//! Laid out as the bank is.
//!
//! The service keeps its todos behind a [`TodoStore`], of the kind its
//! configuration, a [`Storage`], chooses as it starts: a [`TodoTable`],
//! which counts what it holds when asked, or a [`CountedTodoTable`],
//! which keeps the counts in columns of their own and gets them wrong (see
//! there): the implementation a verification catches. [`todo_model`] is the todo list
//! event-sourced, the reference it is verified against.

/// The todos: their commands and queries, the todo they answer, and the stores that keep them.
pub mod todos;

mod todo_app;
mod todo_model;

pub use todo_app::*;
pub use todo_model::*;
pub use todos::*;
