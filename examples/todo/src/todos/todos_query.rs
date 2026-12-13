use super::Todo;
use crate::TodoApp;
use alchemy_domain_test::Exit;
use alchemy_domain_test::driver::Asks;
use alchemy_domain_test::model::Services;
use alchemy_domain_test::query::{Page, PageOptions, Query};
use std::convert::Infallible;
use std::future::ready;

/// Every todo, by id, a page at a time.
#[derive(Debug, Query)]
#[query(rows = Todo)]
pub struct Todos;

/// Two todos a page when the caller does not say.
pub const DEFAULT_TAKE: u32 = 2;
/// Three todos a page at most.
pub const MAX_TAKE: u32 = 3;

impl Asks<Todos> for TodoApp {
    /// The page asked for, at [`DEFAULT_TAKE`] and [`MAX_TAKE`]: its cursor
    /// is its last todo's id while more follow.
    fn ask(
        &mut self,
        (): (),
        page: &PageOptions,
        _: &Services,
    ) -> impl Future<Output = Exit<Page<Todo>, Infallible>> {
        let page = page.request(DEFAULT_TAKE, MAX_TAKE);
        let take = usize::try_from(page.take).unwrap_or(usize::MAX);
        let (entries, more) = self.store.after(page.after.as_deref(), take);
        let cursor = more.then(|| entries.last().map(|todo| todo.id.clone())).flatten();
        ready(Exit::Success(Page { entries, cursor }))
    }
}
