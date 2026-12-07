use super::{Counts, TodoStore};
use crate::TodoApp;
use alchemy_domain_test::driver::Asks;
use alchemy_domain_test::model::Services;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::PageOptions;
use std::future::ready;

/// How many todos are open, and how many done.
#[derive(Debug)]
pub struct TodoCounts;

impl Query for TodoCounts {
    const NAME: &'static str = "TodoCounts";
    type Input = ();
    type Output = Counts;
    type Rejection = Never;
}

impl<T: TodoStore + 'static> Asks<TodoCounts> for TodoApp<T> {
    /// The counts, as the store keeps them.
    fn ask(
        &mut self,
        (): (),
        _: &PageOptions,
        _: &Services,
    ) -> impl Future<Output = Exit<Counts, Never>> {
        ready(Exit::Success(self.store.counts()))
    }
}
