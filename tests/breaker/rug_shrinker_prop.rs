//! Rug #6: Shrinker replay soundness when a flaky/stateful driver fails once and passes on replay.

use alchemy_domain_test::driver::{App, AppDriver, Sends};
use alchemy_domain_test::model::Services;
use alchemy_domain_test::verify::proptest::ProptestFailure;
use alchemy_domain_test::{Command, Defect, Exit, Message, Verify, act};
use proptest::prelude::*;
use std::cell::Cell;
use std::convert::Infallible;
use std::future::Future;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Ping;

struct FlakyApp {
    seen: Rc<Cell<usize>>,
}

impl App for FlakyApp {
    type Config = Rc<Cell<usize>>;
    type Commands = (Ping,);
    type Queries = ();
    fn start(cfg: &Self::Config) -> impl Future<Output = Result<Self, Defect>> {
        std::future::ready(Ok(Self { seen: cfg.clone() }))
    }
    fn stop(self) -> impl Future<Output = ()> {
        std::future::ready(())
    }
}

impl Sends<Ping> for FlakyApp {
    fn send(&mut self, _: Ping, _: &Services) -> impl Future<Output = Exit<(), Infallible>> {
        let n = self.seen.get() + 1;
        self.seen.set(n);
        if n == 1 {
            std::future::ready(Exit::Die(Defect::new("transient once-only failure")))
        } else {
            std::future::ready(Exit::Success(()))
        }
    }
}

#[test]
fn proptest_runner_does_not_swallow_non_reproducing_failure() {
    let seen = Rc::new(Cell::new(0usize));
    let driver = AppDriver::<FlakyApp>::new(seen);
    let strategy = Just(vec![act(Ping)]);
    let outcome = Verify::driver(&driver).proptest().cases(4).run(strategy);
    assert!(
        matches!(outcome, Err(ProptestFailure::NotVerified(_))),
        "non-reproducing failure must not be swallowed as Ok(()), got {outcome:?}"
    );
    let msg = outcome.unwrap_err().to_string();
    assert!(msg.contains("transient once-only failure"), "unexpected message: {msg}");
}
