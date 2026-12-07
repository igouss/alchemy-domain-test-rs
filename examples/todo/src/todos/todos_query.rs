use super::{Todo, TodoStore};
use crate::TodoApp;
use alchemy_domain_test::driver::Asks;
use alchemy_domain_test::model::Services;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::{Page, PageOptions, Take};
use std::future::ready;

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

impl<T: TodoStore + 'static> Asks<Todos> for TodoApp<T> {
    /// The page asked for, its `take` clamped to [`TAKE`]: its cursor is
    /// its last todo's id while more follow.
    fn ask(
        &mut self,
        (): (),
        page: &PageOptions,
        _: &Services,
    ) -> impl Future<Output = Exit<Page<Todo>, Never>> {
        let take = usize::try_from(TAKE.clamp(page.take)).unwrap_or(usize::MAX);
        let (entries, more) = self.store.after(page.after.as_deref(), take);
        let cursor = more.then(|| entries.last().map(|todo| todo.id.clone())).flatten();
        ready(Exit::Success(Page { entries, cursor }))
    }
}
