use super::decision_spec::{Acc, AccEvent, Deposit};
use alchemy_domain_test::host::{Host, block_on};
use alchemy_domain_test::projection::{Projection, Projects};
use alchemy_domain_test::saga::{Executes, Saga, SagaStatus, Signal};
use alchemy_domain_test::stream::{Stream, StreamWrites};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Defect, Effects, Envelope, Fold, Folds, Handles, InMemory,
    Message, Model, Policy, Reacts, Story, Timestamp, Trigger, View,
};
use std::cell::RefCell;
use std::convert::Infallible;
use std::rc::Rc;
use std::time::Duration;

// ============================================================================
// 5. Sagas, Compensations, Signals, Timers, & Conflicting Concurrent Orders
// ============================================================================

#[derive(Clone, Debug, PartialEq, Message)]
struct SigMsg(i64);
#[derive(Debug, Signal)]
#[signal(value = SigMsg)]
struct MySig;

#[derive(Debug, Saga)]
#[saga(input = i64, output = String, rejection = String)]
struct CompSaga;

struct CompSagaExec {
    log: Rc<RefCell<Vec<&'static str>>>,
}
impl Executes<CompSaga> for CompSagaExec {
    async fn run(&self, fx: Effects, _: String, mode: i64) -> Result<String, String> {
        let l1 = self.log.clone();
        fx.compensate(move |_| async move {
            l1.borrow_mut().push("c1");
        })
        .await;
        let l2 = self.log.clone();
        if mode == 1 {
            fx.compensate(move |fx| async move {
                l2.borrow_mut().push("c2-defect");
                fx.defect::<()>("comp boom").await;
            })
            .await;
        } else {
            fx.compensate(move |_| async move {
                l2.borrow_mut().push("c2-panic");
                panic!("comp panic");
            })
            .await;
        }
        let l3 = self.log.clone();
        fx.compensate(move |_| async move {
            l3.borrow_mut().push("c3");
        })
        .await;
        Err("abort".into())
    }
}

#[test]
fn saga_lifo_compensations_continue_after_defect() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let l = log.clone();
    let model = Model::builder("SagaCompM")
        .saga(CompSaga, move |_| CompSagaExec { log: l.clone() })
        .build()
        .unwrap();
    let host = Host::builder(model).build().unwrap();
    host.start(CompSaga, "k", 1).unwrap();
    block_on(host.settle()).unwrap();
    assert_eq!(
        *log.borrow(),
        vec!["c3", "c2-defect", "c1"],
        "earlier compensations must still run LIFO when middle one defects"
    );
}

#[test]
fn saga_signal_is_sticky_once_completed() {
    // Upstream Deferred signal semantics: completing a signal resolves it permanently.
    #[derive(Debug, Saga)]
    #[saga(output = (Option<SigMsg>, Option<SigMsg>))]
    struct TwoWaits;
    struct TwoWaitsExec;
    impl Executes<TwoWaits> for TwoWaitsExec {
        async fn run(
            &self,
            fx: Effects,
            _: String,
            (): (),
        ) -> Result<(Option<SigMsg>, Option<SigMsg>), Infallible> {
            let first = fx.wait_for(MySig, Duration::from_secs(10)).await;
            let second = fx.wait_for(MySig, Duration::from_secs(10)).await;
            Ok((first, second))
        }
    }

    let model = Model::builder("StickySigM").saga(TwoWaits, |_| TwoWaitsExec).build().unwrap();
    let host = Host::builder(model).start(Timestamp::from_millis(0)).build().unwrap();
    host.start(TwoWaits, "s1", ()).unwrap();
    block_on(host.settle()).unwrap();
    host.advance(Duration::from_secs(5));
    host.signal(TwoWaits, "s1", MySig, SigMsg(1)).unwrap();
    block_on(host.settle()).unwrap();
    assert_eq!(
        host.status(TwoWaits, "s1").unwrap(),
        SagaStatus::Completed((Some(SigMsg(1)), Some(SigMsg(1))))
    );
}

#[test]
fn effects_all_empty_and_race_cancels_loser_timer() {
    #[derive(Debug, Saga)]
    #[saga(output = i64)]
    struct RaceSaga;
    struct RaceExec;
    impl Executes<RaceSaga> for RaceExec {
        async fn run(&self, fx: Effects, _: String, (): ()) -> Result<i64, Infallible> {
            let empty: Vec<std::future::Ready<i64>> = vec![];
            let res = alchemy_domain_test::effects::all(empty).await;
            assert_eq!(res, Vec::<i64>::new());
            let winner = alchemy_domain_test::effects::race([
                Box::pin(async {
                    fx.sleep(Duration::from_secs(5)).await;
                    1i64
                }) as std::pin::Pin<Box<dyn std::future::Future<Output = i64>>>,
                Box::pin(async {
                    fx.sleep(Duration::from_secs(100)).await;
                    2i64
                }) as std::pin::Pin<Box<dyn std::future::Future<Output = i64>>>,
            ])
            .await;
            Ok(winner)
        }
    }
    let model = Model::builder("RaceM").saga(RaceSaga, |_| RaceExec).build().unwrap();
    let host = Host::builder(model).start(Timestamp::from_millis(0)).build().unwrap();
    host.start(RaceSaga, "r1", ()).unwrap();
    block_on(host.settle()).unwrap();
    host.advance(Duration::from_secs(5));
    block_on(host.settle()).unwrap();
    assert_eq!(host.status(RaceSaga, "r1").unwrap(), SagaStatus::Completed(1));
    assert_eq!(host.next_wake(), None, "loser sleep timer should be cancelled after race");
}

#[test]
fn story_explores_read_write_conflicts_for_state_view_and_stream() {
    check_read_write_conflict(0, "state");
    check_read_write_conflict(1, "view");
    check_read_write_conflict(2, "stream");
}

fn check_read_write_conflict(mode: u8, label: &str) {
    use conflict_fixture::{
        AccProj, AccStream, AccView, Go, GoEvent, Obs, ObsEvent, ReaderPol, StartGo, WriterPol,
    };

    let model = Model::builder("ConflictM")
        .aggregate(Go)
        .aggregate(Acc)
        .aggregate(Obs)
        .view(AccView)
        .stream(AccStream)
        .projection(|_| AccProj)
        .policy(move |_| ReaderPol { mode })
        .policy(|_| WriterPol)
        .build()
        .unwrap();
    let failed = Story::new()
        .when(StartGo)
        .then(Go::at("g"), [GoEvent::Started])
        .then(Acc::at("a-1"), [AccEvent::Deposited { amount: 10 }])
        .then(Obs::at("o"), [ObsEvent::Observed(0)])
        .outcome_on(&InMemory::new(model));
    assert!(
        failed.is_err(),
        "Story failed to explore Writer-before-Reader conflict order for read kind '{label}'"
    );
}

mod conflict_fixture {
    use super::*;

    #[derive(Debug, Block)]
    pub(super) struct Go;
    #[derive(Clone, Debug, PartialEq, Message)]
    pub(super) enum GoEvent {
        Started,
    }
    impl Aggregate for Go {
        type State = ();
        type Event = GoEvent;
        type Commands = StartGo;
        fn evolve((): (), _: &GoEvent, _: &Envelope<'_>) {}
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    pub(super) struct StartGo;
    impl Handles<StartGo> for Go {
        fn target(_: &StartGo) -> String {
            "g".into()
        }
        fn decide((): &(), _: &StartGo, _: &Cx<'_>) -> Result<Vec<GoEvent>, Infallible> {
            Ok(vec![GoEvent::Started])
        }
    }

    #[derive(Debug, Block)]
    pub(super) struct Obs;
    #[derive(Clone, Debug, PartialEq, Message)]
    pub(super) enum ObsEvent {
        Observed(i64),
    }
    impl Aggregate for Obs {
        type State = ();
        type Event = ObsEvent;
        type Commands = RecordObs;
        fn evolve((): (), _: &ObsEvent, _: &Envelope<'_>) {}
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    pub(super) struct RecordObs(i64);
    impl Handles<RecordObs> for Obs {
        fn target(_: &RecordObs) -> String {
            "o".into()
        }
        fn decide((): &(), c: &RecordObs, _: &Cx<'_>) -> Result<Vec<ObsEvent>, Infallible> {
            Ok(vec![ObsEvent::Observed(c.0)])
        }
    }

    #[derive(Debug, View)]
    #[view(sources(Acc), state = i64)]
    pub(super) struct AccView;
    impl Folds<Acc> for AccView {
        fn fold(s: i64, f: &Fold<'_, Acc>) -> i64 {
            match f.event {
                AccEvent::Deposited { amount } => s + amount,
                AccEvent::Withdrew { amount } => s - amount,
            }
        }
    }

    #[derive(Debug, Stream)]
    #[stream(event = AccEvent)]
    pub(super) struct AccStream;
    #[derive(Debug, Projection)]
    #[projection(sources(Acc), writes(AccStream))]
    pub(super) struct AccProj;
    impl Projects<Acc> for AccProj {
        fn project(&mut self, f: &Fold<'_, Acc>, out: &mut StreamWrites) -> Result<(), Defect> {
            out.append(AccStream, f.event.clone());
            Ok(())
        }
    }

    #[derive(Debug, Policy)]
    #[policy(sources(Go))]
    pub(super) struct WriterPol;
    impl Reacts<Go> for WriterPol {
        async fn react(&self, fx: Effects, _: Trigger<Go>) {
            let _ = fx.send(Deposit { id: "a-1".into(), amount: 10 }).await;
        }
    }

    #[derive(Debug, Policy)]
    #[policy(sources(Go))]
    pub(super) struct ReaderPol {
        pub(super) mode: u8,
    }
    impl Reacts<Go> for ReaderPol {
        async fn react(&self, fx: Effects, _: Trigger<Go>) {
            let seen = match self.mode {
                0 => fx.state(Acc::at("a-1")).await.balance,
                1 => fx.view(AccView, "a-1").await.unwrap_or(0),
                _ => i64::try_from(fx.entries(AccStream, "a-1").await.len()).unwrap() * 10,
            };
            let _ = fx.send(RecordObs(seen)).await;
        }
    }
}
