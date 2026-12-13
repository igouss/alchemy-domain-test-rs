//! A story that looks inside the model, run on an application's driver.
use alchemy_domain_test::driver::{App, AppDriver};
use alchemy_domain_test::{Aggregate, Defect, Story};
use bank_domain::Account;
use std::future::{Future, ready};

struct Teller;

impl App for Teller {
    type Config = ();
    type Commands = ();
    type Queries = ();
    fn start((): &()) -> impl Future<Output = Result<Teller, Defect>> {
        ready(Ok(Teller))
    }
}

fn main() {
    Story::new().then_nothing(&Account::at("a-1")).check_on(&AppDriver::<Teller>::new(()));
}
