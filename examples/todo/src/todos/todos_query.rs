use super::{Todo, TodoStore};
use crate::TodoApp;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::{Page, PageRequest, Take};

/// Every todo, by id, a page at a time.
#[derive(Debug)]
pub struct Todos;

impl Query for Todos {
    const NAME: &'static str = "Todos";
    type Input = ();
    type Output = Page<Todo>;
    type Rejection = Never;
}

/// Two todos a page, three at most.
pub const TAKE: Take = Take { default: 2, max: 3 };

/// The page asked for: its cursor is its last todo's id while more follow.
pub fn todos<T: TodoStore>(app: &TodoApp<T>, page: &PageRequest) -> Exit<Page<Todo>, Never> {
    let take = usize::try_from(page.take).unwrap_or(usize::MAX);
    let (entries, more) = app.store.after(page.after.as_deref(), take);
    let cursor = more
        .then(|| entries.last().map(|todo| todo.id.clone()))
        .flatten();
    Exit::Success(Page { entries, cursor })
}
