use super::Counts;
use crate::TodoApp;
use alchemy_domain_test::Exit;
use alchemy_domain_test::driver::Asks;
use alchemy_domain_test::model::Services;
use alchemy_domain_test::query::{PageOptions, Query};
use std::convert::Infallible;
use std::future::ready;

/// How many todos are open, and how many done.
#[derive(Debug, Query)]
#[query(output = Counts)]
pub struct TodoCounts;

impl Asks<TodoCounts> for TodoApp {
    /// The counts, as the store keeps them.
    fn ask(
        &mut self,
        (): (),
        _: &PageOptions,
        _: &Services,
    ) -> impl Future<Output = Exit<Counts, Infallible>> {
        ready(Exit::Success(self.store.counts()))
    }
}
