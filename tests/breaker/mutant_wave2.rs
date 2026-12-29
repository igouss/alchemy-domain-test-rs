//! Coverage-climb and Wave-2 verification tests for `host::error` and `telemetry::name`.

use alchemy_domain_test::decision::{Decision, Slot};
use alchemy_domain_test::effects::Due;
use alchemy_domain_test::host::{Host, HostError, block_on};
use alchemy_domain_test::projection::{Projection, Projects};
use alchemy_domain_test::query::Query;
use alchemy_domain_test::rewrite::{Compaction, Compacts, Rewrite};
use alchemy_domain_test::saga::{Executes, Operation, Saga, Signal};
use alchemy_domain_test::stream::{Stream, StreamWrites};
use alchemy_domain_test::telemetry::{ParseSpanNameError, SpanName};
use alchemy_domain_test::verify::LockMode;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Defect, Effects, Envelope, Fold, Folds, Handles, InMemory,
    Invariant, Message, Model, Policy, Reacts, Timestamp, Trigger, Verify, View, act, rule,
};
use std::cell::Cell;
use std::convert::Infallible;
use std::error::Error;
use std::rc::Rc;
use std::time::Duration;

#[test]
fn span_name_all_const_constructors_and_parse_errors() {
    use span_name_fixture::{
        Audit, Balance, BringForward, Debit, Ledger, Payout, Rename, ScoreOp, Scorer, Statement,
        TransferDec, Wallet,
    };
    let _ = Scorer;

    assert_span_names([
        (SpanName::send::<Wallet, Debit>(), "Domain.send Wallet.Debit"),
        (SpanName::send_decision::<TransferDec>(), "Domain.send Transfer"),
        (SpanName::decide::<Wallet, Debit>(), "Domain.decide Wallet.Debit"),
        (SpanName::decide_decision::<TransferDec>(), "Domain.decide Transfer"),
        (SpanName::receipt::<Wallet, Debit>(), "Domain.receipt Wallet.Debit"),
        (SpanName::schedule::<Wallet, Debit>(), "Domain.schedule Wallet.Debit"),
        (SpanName::unschedule::<Wallet>(), "Domain.unschedule Wallet"),
        (SpanName::policy::<Audit>(), "Domain.policy Audit"),
        (SpanName::view::<Balance>(), "Domain.view Balance"),
        (SpanName::projection::<Ledger>(), "Domain.projection Ledger"),
        (SpanName::saga::<Payout>(), "Domain.saga Payout"),
        (SpanName::external::<ScoreOp>(), "Domain.external Scorer.score"),
        (SpanName::query::<Statement>(), "Domain.query Statement"),
        (SpanName::validate::<Balance>(), "Domain.validate Balance"),
        (SpanName::rewrite::<Rename>(), "Domain.rewrite Wallet.Rename"),
        (SpanName::compact::<BringForward>(), "Domain.compact Wallet.BringForward"),
        (SpanName::compaction::<BringForward>(), "Domain.compaction BringForward"),
    ]);
}

mod span_name_fixture {
    use super::*;

    #[derive(Debug, Block)]
    pub(super) struct Wallet;
    #[derive(Clone, Debug, PartialEq, Message)]
    pub(super) enum WalletEv {
        Hit,
    }
    impl Aggregate for Wallet {
        type State = ();
        type Event = WalletEv;
        type Commands = Debit;
        fn evolve((): (), _: &WalletEv, _: &Envelope<'_>) {}
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    pub(super) struct Debit;
    impl Handles<Debit> for Wallet {
        fn target(_: &Debit) -> String {
            "w".into()
        }
        fn decide((): &(), _: &Debit, _: &Cx<'_>) -> Result<Vec<WalletEv>, Infallible> {
            Ok(vec![WalletEv::Hit])
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    pub(super) struct Transfer;
    #[derive(Debug, Block)]
    pub(super) struct TransferDec;
    impl Decision for TransferDec {
        type Command = Transfer;
        type Reads = Slot<Wallet>;
        fn reads(_: &Transfer) -> String {
            "w".into()
        }
        fn decide(_: &mut Self::Reads, _: &Transfer, _: &Cx<'_>) -> Result<(), Infallible> {
            Ok(())
        }
    }
    #[derive(Debug, Block)]
    pub(super) struct Audit;
    impl Policy for Audit {
        type Sources = (Wallet,);
    }
    impl Reacts<Wallet> for Audit {
        fn react(&self, _: Effects, _: Trigger<Wallet>) -> impl Future<Output = ()> {
            std::future::ready(())
        }
    }
    #[derive(Debug, Block)]
    pub(super) struct Balance;
    impl View for Balance {
        type State = ();
        type Event = ();
        type Context = ();
        type Rejection = Infallible;
        type Sources = (Wallet,);
    }
    impl Folds<Wallet> for Balance {
        fn fold((): (), _: &Fold<'_, Wallet>) {}
    }
    #[derive(Debug, Stream)]
    #[stream(event = WalletEv)]
    pub(super) struct LedgerStream;
    #[derive(Debug, Projection)]
    #[projection(sources(Wallet), writes(LedgerStream))]
    pub(super) struct Ledger;
    impl Projects<Wallet> for Ledger {
        fn project(&mut self, _: &Fold<'_, Wallet>, _: &mut StreamWrites) -> Result<(), Defect> {
            Ok(())
        }
    }
    #[derive(Debug, Saga)]
    pub(super) struct Payout;
    impl Executes<Payout> for Payout {
        fn run(
            &self,
            _: Effects,
            _: String,
            (): (),
        ) -> impl Future<Output = Result<(), Infallible>> {
            std::future::ready(Ok(()))
        }
    }
    #[derive(Debug, Block)]
    pub(super) struct Scorer;
    #[derive(Clone, Debug, PartialEq, Message)]
    pub(super) struct ScoreOp;
    impl Operation for ScoreOp {
        const SYSTEM: &'static str = "Scorer";
        const NAME: &'static str = "score";
        type Output = ();
        type Error = Infallible;
    }
    #[derive(Query)]
    #[query(output = ())]
    pub(super) struct Statement;
    #[derive(Clone, Debug, PartialEq, Message, Block)]
    pub(super) struct Rename;
    impl Rewrite for Rename {
        type Aggregate = Wallet;
    }
    #[derive(Debug, Block)]
    pub(super) struct BringForward;
    impl Compaction for BringForward {
        type Aggregate = Wallet;
        fn rollup((): &(), _: &str, _: u64) -> Vec<WalletEv> {
            vec![]
        }
    }
    impl Compacts<BringForward> for BringForward {}
}

fn assert_span_names(cases: [(SpanName, &str); 17]) {
    for (name, expected) in cases {
        let shown = name.to_string();
        assert_eq!(shown, expected);
        assert_eq!(SpanName::parse(&shown), Some(name.clone()));
        assert_eq!(shown.parse::<SpanName>(), Ok(name));
    }
    let err: ParseSpanNameError = "bad".parse::<SpanName>().unwrap_err();
    assert_eq!(err.input(), "bad");
    assert!(err.to_string().contains("bad"));
}

#[test]
fn host_error_display_and_sources_across_variants() {
    #[derive(Debug, Block)]
    struct BoxAgg;
    #[derive(Clone, Debug, PartialEq, Message)]
    enum BoxEv {
        Hit,
    }
    impl Aggregate for BoxAgg {
        type State = ();
        type Event = BoxEv;
        type Commands = Hit;
        fn evolve((): (), _: &BoxEv, _: &Envelope<'_>) {}
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct Hit;
    impl Handles<Hit> for BoxAgg {
        fn target(_: &Hit) -> String {
            "1".into()
        }
        fn decide((): &(), _: &Hit, _: &Cx<'_>) -> Result<Vec<BoxEv>, Infallible> {
            Ok(vec![BoxEv::Hit])
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct Ghost;
    #[derive(Clone, Debug, PartialEq, Message, Block)]
    struct NoopRw;
    impl Rewrite for NoopRw {
        type Aggregate = BoxAgg;
    }
    #[derive(Debug, Saga)]
    struct DieSaga;
    impl Executes<DieSaga> for DieSaga {
        async fn run(&self, fx: Effects, _: String, (): ()) -> Result<(), Infallible> {
            fx.defect::<()>(Defect::new("saga boom")).await;
            Ok(())
        }
    }

    let model =
        Model::builder("ErrM").aggregate(BoxAgg).saga(DieSaga, |_| DieSaga).build().unwrap();
    let host = Host::builder(model).start(Timestamp::from_millis(1000)).build().unwrap();

    // NotInModel
    let e_missing = host.send(Ghost).unwrap_err();
    assert!(e_missing.source().is_some());
    assert_ne!(e_missing.to_string(), "");

    // Unscheduled
    let e_unsched = host.unschedule(BoxAgg::at("1"), "missing").unwrap_err();
    assert!(e_unsched.source().is_some());
    assert!(e_unsched.to_string().contains("missing"));

    // ClockMovedBack
    let e_clock = host.set_clock(Timestamp::from_millis(0)).unwrap_err();
    assert!(e_clock.source().is_none());
    assert!(e_clock.to_string().contains("clock cannot move back"));

    // NeverRan: receipt from another host's rewrite
    let m_other = Model::builder("ErrM2").aggregate(BoxAgg).rewrite::<NoopRw>().build().unwrap();
    let host_other = Host::builder(m_other).build().unwrap();
    let foreign_receipt = host_other.rewrite(BoxAgg::at("1"), NoopRw).unwrap();
    let e_never = host.rewritten(&foreign_receipt).unwrap_err();
    assert!(e_never.source().is_none());
    assert!(e_never.to_string().contains("no rewrite ran"));

    // Schedule + settle + Died
    host.schedule(Hit, Due::after(Duration::from_secs(1))).unwrap();
    host.start(DieSaga, "k1", ()).unwrap();
    let _ = block_on(host.settle());
    let e_died = block_on(host.result(DieSaga, "k1")).unwrap_err();
    assert!(matches!(e_died, HostError::Died(_)));
    assert!(e_died.source().is_some());
    assert!(e_died.to_string().contains("died"));

    // Unregistered rewrite -> NotInModel
    let e_rw = host.rewrite(BoxAgg::at("1"), NoopRw).unwrap_err();
    assert!(e_rw.source().is_some());
    let _ = e_rw.to_string();
}

#[test]
fn wave2_saga_effects_and_lock_edge_kills() {
    check_wave2_saga_effects();
    check_wave2_lock_directory_error();
}

fn check_wave2_saga_effects() {
    #[derive(Debug, Saga)]
    #[saga(output = i64)]
    struct WaitSaga;
    #[derive(Clone, Debug, PartialEq, Message)]
    struct GoVal(i64);
    #[derive(Debug, Signal)]
    #[signal(value = GoVal)]
    struct Go;
    struct WaitExec(Rc<Cell<usize>>);
    impl Executes<WaitSaga> for WaitExec {
        async fn run(&self, fx: Effects, _: String, (): ()) -> Result<i64, Infallible> {
            let c = self.0.clone();
            fx.compensate(move |_| async move {
                c.set(c.get() + 1);
            })
            .await;
            let got = fx.wait(Go).await.0;
            Ok(got)
        }
    }

    #[derive(Debug, Saga)]
    struct ControllerSaga;
    struct CtrlExec;
    impl Executes<ControllerSaga> for CtrlExec {
        async fn run(&self, fx: Effects, key: String, (): ()) -> Result<(), Infallible> {
            if key == "sig" {
                fx.saga(WaitSaga, "s-sig").await.signal(Go, GoVal(42));
            } else {
                fx.saga(WaitSaga, "s-int").await.interrupt();
            }
            Ok(())
        }
    }

    #[derive(Debug, Saga)]
    struct CompDieSaga;
    struct CompDieExec(Rc<Cell<usize>>);
    impl Executes<CompDieSaga> for CompDieExec {
        async fn run(&self, fx: Effects, _: String, (): ()) -> Result<(), Infallible> {
            let c = self.0.clone();
            fx.compensate(move |fx2| async move {
                c.set(c.get() + 1);
                fx2.defect::<()>(Defect::new("comp died")).await;
            })
            .await;
            fx.sleep(Duration::from_secs(100)).await;
            Ok(())
        }
    }

    let comps = Rc::new(Cell::new(0));
    let c1 = comps.clone();
    let cd = Rc::new(Cell::new(0));
    let cd1 = cd.clone();
    let model = Model::builder("SagaFxM")
        .saga(WaitSaga, move |_| WaitExec(c1.clone()))
        .saga(ControllerSaga, |_| CtrlExec)
        .saga(CompDieSaga, move |_| CompDieExec(cd1.clone()))
        .build()
        .unwrap();
    let host = Host::builder(model).build().unwrap();

    // Signal via Effects::signal_run
    host.start(WaitSaga, "s-sig", ()).unwrap();
    host.start(ControllerSaga, "sig", ()).unwrap();
    block_on(host.settle()).unwrap();
    assert_eq!(block_on(host.result(WaitSaga, "s-sig")).unwrap(), 42);

    // Interrupt via Effects::interrupt_run (runs compensation!)
    host.start(WaitSaga, "s-int", ()).unwrap();
    host.start(ControllerSaga, "int", ()).unwrap();
    block_on(host.settle()).unwrap();
    assert!(matches!(block_on(host.result(WaitSaga, "s-int")), Err(HostError::Interrupted)));
    assert_eq!(comps.get(), 1);

    // Compensation dying via defect cuts compensation short and ends run Died("comp died")
    host.start(CompDieSaga, "cd-1", ()).unwrap();
    block_on(host.settle()).unwrap();
    host.interrupt(CompDieSaga, "cd-1").unwrap();
    block_on(host.settle()).unwrap();
    assert_eq!(cd.get(), 1);
    let err = block_on(host.result(CompDieSaga, "cd-1")).unwrap_err();
    assert!(err.to_string().contains("comp died"), "expected comp died: {err}");
}

fn check_wave2_lock_directory_error() {
    #[derive(Debug, Block)]
    struct LockAgg;
    #[derive(Clone, Debug, PartialEq, Message)]
    enum LockEv {
        Hit,
    }
    impl Aggregate for LockAgg {
        type State = ();
        type Event = LockEv;
        type Commands = HitLock;
        fn evolve((): (), _: &LockEv, _: &Envelope<'_>) {}
        fn invariants() -> Vec<Invariant<()>> {
            vec![Invariant::new("Ok", rule!(|(): &()| true))]
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct HitLock;
    impl Handles<HitLock> for LockAgg {
        fn target(_: &HitLock) -> String {
            "1".into()
        }
        fn decide((): &(), _: &HitLock, _: &Cx<'_>) -> Result<Vec<LockEv>, Infallible> {
            Ok(vec![LockEv::Hit])
        }
    }

    // Verify::lock against a directory (non-NotFound IO error) fails cleanly
    let lock_dir =
        std::path::PathBuf::from(format!("/tmp/alchemy_lock_dir_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&lock_dir);
    std::fs::create_dir_all(&lock_dir).unwrap();
    let lm = Model::builder("LockDirM").aggregate(LockAgg).build().unwrap();
    let dir_err = Verify::new(&InMemory::new(lm))
        .commands([act(HitLock)])
        .depth(1)
        .walks(0, 0)
        .lock_with(&lock_dir, LockMode::Check)
        .run()
        .unwrap_err();
    let _ = std::fs::remove_dir_all(&lock_dir);
    assert!(
        dir_err.message().contains("is not a lock file"),
        "non-NotFound error must report not a lock file: {}",
        dir_err.message()
    );
}
