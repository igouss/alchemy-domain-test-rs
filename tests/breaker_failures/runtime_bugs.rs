use alchemy_domain_test::decision::{Decision, Slot};
use alchemy_domain_test::driver::{App, AppDriver, Sends};
use alchemy_domain_test::host::{Host, HostError, SendOptions, block_on};
use alchemy_domain_test::model::Services;
use alchemy_domain_test::saga::{Executes, Saga};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Exit, Message, Model, Story, Verify, act,
};
use std::cell::{Cell, RefCell};
use std::convert::Infallible;
use std::rc::Rc;

// 5. Decision command ID reuse never checks payload fingerprint
//    (src/runtime/decide/mod.rs:193-204, src/runtime/decide/decision.rs:254-265)
//    Contract: docs/stories.md / Effects::send_as: another command sent under a
//    caller-named id must fail with CommandIdReused.
// ----------------------------------------------------------------------------

#[test]
#[ignore = "known bug reproducer: decision command id reuse ignores payload fingerprint"]
fn bug_decision_command_id_reuse_ignores_fingerprint() {
    #[derive(Debug, Block)]
    struct Bucket;
    #[derive(Clone, Debug, Default, PartialEq, Message)]
    struct BucketState(i64);
    #[derive(Clone, Debug, PartialEq, Message)]
    enum BucketEvent {
        Added(i64),
    }
    impl Aggregate for Bucket {
        type State = BucketState;
        type Event = BucketEvent;
        type Commands = ();
        fn evolve(s: BucketState, e: &BucketEvent, _: &Envelope<'_>) -> BucketState {
            let BucketEvent::Added(n) = e;
            BucketState(s.0 + n)
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct AddTwo {
        a: String,
        b: String,
        amount: i64,
    }
    #[derive(Debug, Block)]
    struct AddTwoDec;
    impl Decision for AddTwoDec {
        type Command = AddTwo;
        type Reads = (Slot<Bucket>, Slot<Bucket>);
        fn reads(c: &AddTwo) -> (String, String) {
            (c.a.clone(), c.b.clone())
        }
        fn decide((a, b): &mut Self::Reads, c: &AddTwo, _: &Cx<'_>) -> Result<(), Infallible> {
            a.record(BucketEvent::Added(c.amount));
            b.record(BucketEvent::Added(c.amount));
            Ok(())
        }
    }

    let model = Model::builder("DecIdem").aggregate(Bucket).decision(AddTwoDec).build().unwrap();
    let host = Host::builder(model).build().unwrap();

    host.send_with(AddTwo { a: "x".into(), b: "y".into(), amount: 10 }, SendOptions::id("same-id"))
        .expect("first decision accepted");

    let second = host.send_with(
        AddTwo { a: "x".into(), b: "y".into(), amount: 999 },
        SendOptions::id("same-id"),
    );
    assert!(
        matches!(second, Err(HostError::CommandIdReused(_))),
        "reusing caller-named command id on a decision with a different payload must return CommandIdReused, got {second:?}"
    );
}

// ----------------------------------------------------------------------------
// 6. App::stop is skipped when a handler panics
//    (src/story/session.rs:27-28, src/verify/driver/sequence.rs:108-115)
//    Contract: docs/systems-that-are-not-event-sourced.md: "`App::stop` tears it
//    down after every passing or failing run".
// ----------------------------------------------------------------------------

#[test]
#[ignore = "known bug reproducer: App::stop skipped on handler panic in story"]
fn bug_app_stop_skipped_on_handler_panic_in_story() {
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct Boom;
    struct PanickingApp(Rc<Cell<usize>>);
    impl App for PanickingApp {
        type Config = Rc<Cell<usize>>;
        type Commands = (Boom,);
        type Queries = ();
        fn start(
            stops: &Self::Config,
        ) -> impl Future<Output = Result<Self, alchemy_domain_test::Defect>> {
            std::future::ready(Ok(Self(stops.clone())))
        }
        async fn stop(self) {
            self.0.set(self.0.get() + 1);
        }
    }
    impl Sends<Boom> for PanickingApp {
        async fn send(&mut self, _: Boom, _: &Services) -> Exit<(), Infallible> {
            panic!("handler boom");
        }
    }

    let stops = Rc::new(Cell::new(0));
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        Story::new()
            .when(Boom)
            .replied(())
            .outcome_on(&AppDriver::<PanickingApp>::new(stops.clone()))
    }));
    assert_eq!(stops.get(), 1, "App::stop must run even when a handler panics during a story");
}

#[test]
#[ignore = "known bug reproducer: App::stop skipped on handler panic in Verify::driver"]
fn bug_app_stop_skipped_on_handler_panic_in_verify_driver() {
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct Boom;
    struct PanickingApp(Rc<Cell<usize>>);
    impl App for PanickingApp {
        type Config = Rc<Cell<usize>>;
        type Commands = (Boom,);
        type Queries = ();
        fn start(
            stops: &Self::Config,
        ) -> impl Future<Output = Result<Self, alchemy_domain_test::Defect>> {
            std::future::ready(Ok(Self(stops.clone())))
        }
        async fn stop(self) {
            self.0.set(self.0.get() + 1);
        }
    }
    impl Sends<Boom> for PanickingApp {
        async fn send(&mut self, _: Boom, _: &Services) -> Exit<(), Infallible> {
            panic!("handler boom");
        }
    }

    let stops = Rc::new(Cell::new(0));
    let driver = AppDriver::<PanickingApp>::new(stops.clone());
    let _ = Verify::driver(&driver).commands([act(Boom)]).depth(1).walks(0, 0).run();
    assert_eq!(
        stops.get(),
        1,
        "App::stop must run even when a handler panics during Verify::driver"
    );
}

// ----------------------------------------------------------------------------
// 7. Panicking saga compensation skips earlier compensations
//    (src/runtime/effects/sagas.rs:95-103)
//    Contract: docs/policies-sagas-external-systems.md: "Compensations registered
//    via `cx.compensate(..)` run LIFO whenever a saga rejects, dies, or is
//    interrupted, and all remaining compensations still run if one dies."
// ----------------------------------------------------------------------------

#[test]
#[ignore = "known bug reproducer: panicking saga compensation skips earlier compensations"]
fn bug_saga_panicking_compensation_skips_earlier_compensations() {
    #[derive(Debug, Saga)]
    #[saga(rejection = String)]
    struct CompPanicSaga;
    struct Exec(Rc<RefCell<Vec<&'static str>>>);
    impl Executes<CompPanicSaga> for Exec {
        async fn run(&self, fx: Effects, _: String, (): ()) -> Result<(), String> {
            let l1 = self.0.clone();
            fx.compensate(move |_| async move {
                l1.borrow_mut().push("c1");
            })
            .await;
            let l2 = self.0.clone();
            fx.compensate(move |_| async move {
                l2.borrow_mut().push("c2");
                panic!("compensation panicked");
            })
            .await;
            Err("reject".into())
        }
    }

    let log = Rc::new(RefCell::new(Vec::new()));
    let l = log.clone();
    let model =
        Model::builder("CompPanic").saga(CompPanicSaga, move |_| Exec(l.clone())).build().unwrap();
    let host = Host::builder(model).build().unwrap();
    host.start(CompPanicSaga, "k", ()).unwrap();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = block_on(host.settle());
    }));
    assert_eq!(
        *log.borrow(),
        vec!["c2", "c1"],
        "earlier compensation c1 must still run after c2 panics"
    );
}

// ----------------------------------------------------------------------------
