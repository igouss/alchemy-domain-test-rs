use super::{Counts, TodoStore};
use crate::TodoApp;
use alchemy_domain_test::prelude::*;

/// How many todos are open, and how many done.
#[derive(Debug)]
pub struct TodoCounts;

impl Query for TodoCounts {
    const NAME: &'static str = "TodoCounts";
    type Input = ();
    type Output = Counts;
    type Rejection = Never;
}

/// The counts, as the store keeps them.
pub fn todo_counts<T: TodoStore>(app: &TodoApp<T>) -> Exit<Counts, Never> {
    Exit::Success(app.store.counts())
}
