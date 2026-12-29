use alchemy_domain_test::driver::{App, AppDriver, Asks, Sends};
use alchemy_domain_test::model::Services;
use alchemy_domain_test::query::{PageOptions, Query};
use alchemy_domain_test::story::{any_order, in_order};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Defect, Envelope, Exit, Handles, InMemory, Message, Model,
    Redacted, Story, Timestamp, Verify, act, rule,
};
use std::cell::Cell;
use std::collections::{BTreeSet, VecDeque};
use std::convert::Infallible;
use std::rc::Rc;

// ============================================================================
// 6. Matchers, fmt_code, PageOptions, App Lifecycle, Relations, WireDriver
// ============================================================================

#[test]
fn expected_any_order_backtracking_with_nested_in_order() {
    #[derive(Debug, Block)]
    struct SeqAgg;
    #[derive(Clone, Debug, PartialEq, Message)]
    enum E {
        A,
        B,
        C,
    }
    impl Aggregate for SeqAgg {
        type State = ();
        type Event = E;
        type Commands = Emit;
        fn evolve((): (), _: &E, _: &Envelope<'_>) {}
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct Emit(Vec<E>);
    impl Handles<Emit> for SeqAgg {
        fn target(_: &Emit) -> String {
            "1".into()
        }
        fn decide((): &(), c: &Emit, _: &Cx<'_>) -> Result<Vec<E>, Infallible> {
            Ok(c.0.clone())
        }
    }

    let model = Model::builder("ExpM").aggregate(SeqAgg).build().unwrap();
    // Actual: [A, B, A, C]
    // Expected: any_order([in_order([A, C]), in_order([A, B])])
    // Greedy match of in_order([A, C]) takes index 0 (A) and index 3 (C), leaving [B, A] which FAILS in_order([A, B])!
    // Backtracking matches in_order([A, C]) at [2, 3] and in_order([A, B]) at [0, 1].
    let res = Story::new()
        .when(Emit(vec![E::A, E::B, E::A, E::C]))
        .then(SeqAgg::at("1"), (any_order([in_order([E::A, E::C]), in_order([E::A, E::B])]),))
        .outcome_on(&InMemory::new(model));
    assert!(res.is_ok(), "any_order failed to backtrack over nested in_order groups: {res:?}");
}

#[test]
fn fmt_code_and_redacted_never_leaks() {
    #[derive(Clone, Debug, PartialEq, Message)]
    struct Payload {
        f_one: f64,
        f_neg_zero: f64,
        f_nan: f64,
        f_inf: f64,
        f_ninf: f64,
        s: String,
        ts: Timestamp,
        secret: Redacted<String>,
        set: BTreeSet<i32>,
        dq: VecDeque<i32>,
    }
    struct Fmt<'a, T>(&'a T);
    impl<T: Message> std::fmt::Display for Fmt<'_, T> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            self.0.fmt_code(f)
        }
    }
    let p = Payload {
        f_one: 1.0,
        f_neg_zero: -0.0,
        f_nan: f64::NAN,
        f_inf: f64::INFINITY,
        f_ninf: f64::NEG_INFINITY,
        s: "a\"b\\c\n\t\0".into(),
        ts: Timestamp::from_millis(-1),
        secret: Redacted::new("TOP_SECRET_VALUE".into()),
        set: BTreeSet::from([1, 2]),
        dq: VecDeque::from([3, 4]),
    };
    let code = Fmt(&p).to_string();
    assert!(!code.contains("TOP_SECRET_VALUE"), "fmt_code leaked redacted value: {code}");
    assert!(
        code.contains("<redacted>") || code.contains("Redacted"),
        "unexpected redacted repr: {code}"
    );
}

#[test]
fn page_options_request_boundaries_no_panic() {
    // Per PageOptions::request doc: take is always clamped between 1 and max_take.max(1).
    let req = PageOptions::new().request(10, 0);
    assert_eq!(req.take, 1);

    let req2 = PageOptions::new().take(0).request(10, 0);
    assert_eq!(req2.take, 1);

    let req3 = PageOptions::new().take(u32::MAX).request(10, 50);
    assert_eq!(req3.take, 50);

    let req4 = PageOptions::new().request(0, 50);
    assert!(req4.take <= 50);

    let req5 = PageOptions::new().request(100, 50);
    assert!(req5.take <= 50, "default > max must still be bounded by max");
}

#[test]
fn app_stop_always_runs_on_pass_fail_die_panic_and_conformance() {
    struct LifecycleApp {
        stops: Rc<Cell<usize>>,
        mode: u8,
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct DoOp;
    #[derive(Query)]
    #[query(output = i64)]
    struct QOp;
    impl App for LifecycleApp {
        type Config = (Rc<Cell<usize>>, u8);
        type Commands = (DoOp,);
        type Queries = (QOp,);
        fn start((stops, mode): &Self::Config) -> impl Future<Output = Result<Self, Defect>> {
            std::future::ready(Ok(Self { stops: stops.clone(), mode: *mode }))
        }
        fn stop(self) -> impl Future<Output = ()> {
            self.stops.set(self.stops.get() + 1);
            std::future::ready(())
        }
    }
    impl Sends<DoOp> for LifecycleApp {
        fn send(&mut self, _: DoOp, _: &Services) -> impl Future<Output = Exit<(), Infallible>> {
            let exit = match self.mode {
                1 => Exit::Die(Defect::new("boom")),
                2 => panic!("handler panic"),
                _ => Exit::Success(()),
            };
            std::future::ready(exit)
        }
    }
    impl Asks<QOp> for LifecycleApp {
        fn ask(
            &mut self,
            (): (),
            _: &PageOptions,
            _: &Services,
        ) -> impl Future<Output = Exit<i64, Infallible>> {
            std::future::ready(Exit::Success(i64::from(self.mode)))
        }
    }

    // Passing story
    let stops = Rc::new(Cell::new(0));
    Story::new()
        .when(DoOp)
        .replied(())
        .check_on(&AppDriver::<LifecycleApp>::new((stops.clone(), 0)));
    assert_eq!(stops.get(), 1, "stop must run on pass");

    // Failing story
    let stops = Rc::new(Cell::new(0));
    let _ = Story::new().when(DoOp).replied(()).query(QOp, (), 999).outcome_on(&AppDriver::<
        LifecycleApp,
    >::new((
        stops.clone(),
        0,
    )));
    assert_eq!(stops.get(), 1, "stop must run on failed assertion");

    // Exit::Die
    let stops = Rc::new(Cell::new(0));
    let _ = Story::new()
        .when(DoOp)
        .replied(())
        .outcome_on(&AppDriver::<LifecycleApp>::new((stops.clone(), 1)));
    assert_eq!(stops.get(), 1, "stop must run on Exit::Die");

    // Verify::driver conformance divergence (handler panic case moved to breaker_failures.rs)
    let s1 = Rc::new(Cell::new(0));
    let s2 = Rc::new(Cell::new(0));
    let d1 = AppDriver::<LifecycleApp>::new((s1.clone(), 0));
    let d2 = AppDriver::<LifecycleApp>::new((s2.clone(), 3));
    let _ = Verify::driver(&d1)
        .conforms_to(&d2)
        .probe(QOp, ())
        .commands([act(DoOp)])
        .depth(1)
        .walks(0, 0)
        .run();
    assert!(s1.get() >= 1 && s2.get() >= 1, "stop must run for both system and reference");
}

#[test]
fn relation_checks_every_distinct_ordered_pair_and_never_self() {
    #[derive(Debug, Block)]
    struct Node;
    #[derive(Clone, Debug, Default, PartialEq, Message)]
    struct NodeState(bool);
    #[derive(Clone, Debug, PartialEq, Message)]
    enum NodeEvent {
        Mark,
    }
    impl Aggregate for Node {
        type State = NodeState;
        type Event = NodeEvent;
        type Commands = Mark;
        fn evolve(_: NodeState, _: &NodeEvent, _: &Envelope<'_>) -> NodeState {
            NodeState(true)
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct Mark(String);
    impl Handles<Mark> for Node {
        fn target(c: &Mark) -> String {
            c.0.clone()
        }
        fn decide(_: &NodeState, _: &Mark, _: &Cx<'_>) -> Result<Vec<NodeEvent>, Infallible> {
            Ok(vec![NodeEvent::Mark])
        }
    }

    static PAIRS: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());
    let model = Model::builder("RelM")
        .aggregate(Node)
        .relation(
            "DistinctOrdered",
            (Node, Node),
            rule!(|(a, b)| {
                PAIRS.lock().unwrap().push((a.id().to_string(), b.id().to_string()));
                a.id() != b.id()
            }),
        )
        .build()
        .unwrap();
    PAIRS.lock().unwrap().clear();
    let res = Verify::new(&InMemory::new(model))
        .commands([act(Mark("n1".into())), act(Mark("n2".into()))])
        .depth(2)
        .walks(0, 0)
        .run();
    assert!(res.is_ok(), "relation must never be called with self pair (a, a): {res:?}");
    let pairs = PAIRS.lock().unwrap();
    assert!(pairs.contains(&("n1".into(), "n2".into())), "missing (n1, n2)");
    assert!(pairs.contains(&("n2".into(), "n1".into())), "missing (n2, n1)");
}

#[test]
fn check_step_catching_non_string_panic_payload() {
    #[derive(Debug, Block)]
    struct PanicAgg;
    #[derive(Clone, Debug, Default, PartialEq, Message)]
    struct PState;
    #[derive(Clone, Debug, PartialEq, Message)]
    enum PEvent {
        _X,
    }
    impl Aggregate for PanicAgg {
        type State = PState;
        type Event = PEvent;
        type Commands = Boom;
        fn evolve(s: PState, _: &PEvent, _: &Envelope<'_>) -> PState {
            s
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct Boom;
    impl Handles<Boom> for PanicAgg {
        fn target(_: &Boom) -> String {
            "1".into()
        }
        fn decide(_: &PState, _: &Boom, _: &Cx<'_>) -> Result<Vec<PEvent>, Infallible> {
            std::panic::panic_any(42usize);
        }
    }
    let v = alchemy_domain_test::verify::check_aggregate_step_catching::<PanicAgg, Boom>(
        &PState,
        &Boom,
        &Cx::new(Timestamp::from_millis(0), "c1", &Services::default()),
    )
    .expect_err("non-string panic must be caught as StepViolation");
    assert!(v.is_panic());
    assert_ne!(v.detail(), "");
}
