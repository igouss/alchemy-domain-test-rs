use crate::aggregate::Transition;
use crate::block::Name;
use crate::decision::{Decision, DecisionStep, DecisionTransition, Slot};
use crate::model::Services;
use crate::prelude::*;
use crate::rewrite::{Compaction, Rewrite};
use crate::story::{AsProvided, Probe, Violation};
use crate::verify::{
    RuleId, StepViolationKind, check_aggregate_step, check_aggregate_step_catching,
    check_compaction_step, check_compaction_step_catching, check_decision_step,
    check_decision_step_catching, check_invariants, check_rewrite_step,
    check_rewrite_step_catching,
};
use std::convert::Infallible;

#[derive(Clone, Debug, PartialEq, Message)]
enum WalletEvent {
    Deposited { amount: i64 },
    Withdrew { amount: i64 },
    Closed,
    Reopened,
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
struct WalletState {
    balance: i64,
    closed: bool,
}

#[derive(Debug, Block)]
struct Wallet;

impl Aggregate for Wallet {
    type State = WalletState;
    type Event = WalletEvent;
    type Commands = (Deposit, Withdraw, Close, Reopen);

    fn evolve(state: WalletState, event: &WalletEvent, _: &Envelope<'_>) -> WalletState {
        match event {
            WalletEvent::Deposited { amount } => {
                WalletState { balance: state.balance + amount, ..state }
            }
            WalletEvent::Withdrew { amount } => {
                WalletState { balance: state.balance - amount, ..state }
            }
            WalletEvent::Closed => WalletState { closed: true, ..state },
            WalletEvent::Reopened => WalletState { closed: false, ..state },
        }
    }

    fn invariants() -> Vec<Invariant<WalletState>> {
        vec![Invariant::new("NeverOverdrawn", rule!(|s| s.balance >= 0))]
    }

    fn transitions() -> Vec<Transition<Self>> {
        vec![Transition::new(
            "ClosedStaysClosed",
            rule!(|step| !step.before().closed || step.after().closed),
        )]
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Deposit {
    id: String,
    amount: i64,
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Withdraw {
    id: String,
    amount: i64,
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Close {
    id: String,
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Reopen {
    id: String,
}

impl Handles<Deposit> for Wallet {
    fn target(cmd: &Deposit) -> String {
        cmd.id.clone()
    }
    fn decide(_: &WalletState, cmd: &Deposit, _: &Cx<'_>) -> Result<Vec<WalletEvent>, Infallible> {
        Ok(vec![WalletEvent::Deposited { amount: cmd.amount }])
    }
}

impl Handles<Withdraw> for Wallet {
    fn target(cmd: &Withdraw) -> String {
        cmd.id.clone()
    }
    fn decide(_: &WalletState, cmd: &Withdraw, _: &Cx<'_>) -> Result<Vec<WalletEvent>, Infallible> {
        Ok(vec![WalletEvent::Withdrew { amount: cmd.amount }])
    }
}

impl Handles<Close> for Wallet {
    fn target(cmd: &Close) -> String {
        cmd.id.clone()
    }
    fn decide(_: &WalletState, _: &Close, _: &Cx<'_>) -> Result<Vec<WalletEvent>, Infallible> {
        Ok(vec![WalletEvent::Closed])
    }
}

impl Handles<Reopen> for Wallet {
    fn target(cmd: &Reopen) -> String {
        cmd.id.clone()
    }
    fn decide(_: &WalletState, _: &Reopen, _: &Cx<'_>) -> Result<Vec<WalletEvent>, Infallible> {
        Ok(vec![WalletEvent::Reopened])
    }
}

#[test]
fn run_trace_reuses_verify_setup_across_many_traces_on_model() {
    let model = Model::builder("Wallets").aggregate(Wallet).build().unwrap();
    let verify = Verify::new(&InMemory::new(model));

    let ok = verify.run_trace([
        act(Deposit { id: "w-1".into(), amount: 50 }),
        act(Withdraw { id: "w-1".into(), amount: 20 }),
    ]);
    assert!(ok.is_ok(), "valid trace should pass: {ok:?}");

    let err = verify
        .run_trace([
            act(Deposit { id: "w-1".into(), amount: 10 }),
            act(Withdraw { id: "w-1".into(), amount: 30 }),
        ])
        .expect_err("overdraft trace should fail");
    let breach = err.report().breaches().next().expect("a rule broken");
    assert!(breach.sequence().to_string().contains("NeverOverdrawn"));
}

#[test]
fn run_trace_reuses_verify_setup_on_driver() {
    let model = Model::builder("Wallets").aggregate(Wallet).build().unwrap();
    let driver = InMemory::new(model);
    let verify = Verify::driver(&driver)
        .invariant("AlwaysOk", |_probe: &mut Probe<'_, AsProvided>| async {
            Ok::<(), Violation>(())
        });

    verify.check_trace([act(Deposit { id: "w-1".into(), amount: 10 })]);
    verify.check_trace([
        act(Deposit { id: "w-1".into(), amount: 10 }),
        act(Close { id: "w-1".into() }),
    ]);
}

#[test]
fn pure_step_checkers_validate_invariants_and_transitions() {
    let services = Services::default();
    let now = Timestamp::from_millis(0);
    let cx = Cx::new(now, "cmd-1", &services);

    let initial = WalletState::default();
    assert!(check_invariants::<Wallet>(&initial).is_ok());

    let after =
        check_aggregate_step::<Wallet, _>(&initial, &Deposit { id: "w-1".into(), amount: 40 }, &cx)
            .expect("deposit keeps invariants")
            .expect("deposit accepted");
    assert_eq!(after.balance, 40);

    let invariant_err =
        check_aggregate_step::<Wallet, _>(&after, &Withdraw { id: "w-1".into(), amount: 100 }, &cx)
            .expect_err("overdraft breaks invariant");
    assert_eq!(invariant_err.rule(), Some(&RuleId::new("Wallet", "NeverOverdrawn")));
    assert_eq!(
        invariant_err.kind(),
        &StepViolationKind::Invariant(RuleId::new("Wallet", "NeverOverdrawn"))
    );
    let story = invariant_err.story();
    assert!(story.contains("Story::new()"));
    assert!(story.contains("Withdraw"));

    let closed = WalletState { balance: 0, closed: true };
    let transition_err =
        check_aggregate_step::<Wallet, _>(&closed, &Reopen { id: "w-1".into() }, &cx)
            .expect_err("reopen breaks transition");
    assert_eq!(transition_err.rule(), Some(&RuleId::new("Wallet", "ClosedStaysClosed")));
    assert_eq!(
        transition_err.kind(),
        &StepViolationKind::Transition(RuleId::new("Wallet", "ClosedStaysClosed"))
    );
    assert!(transition_err.story().contains("Reopen"));
}

#[test]
fn pure_step_checker_catches_panics_and_overflows() {
    let services = Services::default();
    let now = Timestamp::from_millis(0);
    let cx = Cx::new(now, "cmd-overflow", &services);

    let state = WalletState { balance: 1, closed: false };
    let err = check_aggregate_step_catching::<Wallet, _>(
        &state,
        &Deposit { id: "w-1".into(), amount: i64::MAX },
        &cx,
    )
    .expect_err("i64::MAX + 1 panics in debug builds");
    assert!(err.is_panic());
    assert_eq!(err.kind(), &StepViolationKind::Panicked { block: Name::of_static("Wallet") });
    assert_eq!(err.rule(), None);
    assert!(err.story().contains("panicked:"));
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct MoveFunds {
    from: String,
    to: String,
    amount: i64,
}

#[derive(Debug)]
struct MoveDecision;

impl Decision for MoveDecision {
    type Command = MoveFunds;
    type Reads = (Slot<Wallet>, Slot<Wallet>);

    fn reads(cmd: &MoveFunds) -> (String, String) {
        (cmd.from.clone(), cmd.to.clone())
    }

    fn decide((from, to): &mut Self::Reads, cmd: &MoveFunds, _: &Cx<'_>) -> Result<(), Infallible> {
        from.record(WalletEvent::Withdrew { amount: cmd.amount });
        to.record(WalletEvent::Deposited { amount: cmd.amount });
        Ok(())
    }

    fn transitions() -> Vec<DecisionTransition<Self>> {
        vec![DecisionTransition::new(
            "MoneyIsConserved",
            rule!(|step: &DecisionStep<'_, Self>| {
                let total = |(a, b): &Self::Reads| a.state().balance + b.state().balance;
                total(step.after()) == total(step.before())
            }),
        )]
    }
}

#[derive(Debug)]
struct LeakyMoveDecision;

impl Decision for LeakyMoveDecision {
    type Command = MoveFunds;
    type Reads = (Slot<Wallet>, Slot<Wallet>);

    fn reads(cmd: &MoveFunds) -> (String, String) {
        (cmd.from.clone(), cmd.to.clone())
    }

    fn decide(
        (from, _to): &mut Self::Reads,
        cmd: &MoveFunds,
        _: &Cx<'_>,
    ) -> Result<(), Infallible> {
        from.record(WalletEvent::Withdrew { amount: cmd.amount });
        Ok(())
    }

    fn transitions() -> Vec<DecisionTransition<Self>> {
        vec![DecisionTransition::new(
            "MoneyIsConserved",
            rule!(|step: &DecisionStep<'_, Self>| {
                let total = |(a, b): &Self::Reads| a.state().balance + b.state().balance;
                total(step.after()) == total(step.before())
            }),
        )]
    }
}

#[test]
fn decision_step_checker_validates_invariants_transitions_and_panics() {
    let services = Services::default();
    let now = Timestamp::from_millis(0);
    let cx = Cx::new(now, "dec-1", &services);

    let states =
        (WalletState { balance: 100, closed: false }, WalletState { balance: 20, closed: false });
    let cmd = MoveFunds { from: "a".into(), to: "b".into(), amount: 30 };

    let (from_after, to_after) = check_decision_step::<MoveDecision>(&states, &cmd, &cx)
        .expect("valid transfer keeps all rules")
        .expect("transfer accepted");
    assert_eq!((from_after.balance, to_after.balance), (70, 50));

    let overdraft = MoveFunds { from: "a".into(), to: "b".into(), amount: 150 };
    let inv_err = check_decision_step::<MoveDecision>(&states, &overdraft, &cx)
        .expect_err("overdraft breaks Wallet.NeverOverdrawn");
    assert_eq!(inv_err.rule(), Some(&RuleId::new("Wallet", "NeverOverdrawn")));
    assert_eq!(
        inv_err.kind(),
        &StepViolationKind::Invariant(RuleId::new("Wallet", "NeverOverdrawn"))
    );
    assert!(inv_err.story().contains("MoveFunds"));

    let leaky_err = check_decision_step::<LeakyMoveDecision>(&states, &cmd, &cx)
        .expect_err("leaky transfer breaks MoneyIsConserved");
    assert_eq!(leaky_err.rule(), Some(&RuleId::new("MoveFunds", "MoneyIsConserved")));
    assert_eq!(
        leaky_err.kind(),
        &StepViolationKind::DecisionTransition(RuleId::new("MoveFunds", "MoneyIsConserved"))
    );
    assert!(leaky_err.story().contains("MoveFunds"));

    let overflow_states = (
        WalletState { balance: 100, closed: false },
        WalletState { balance: i64::MAX, closed: false },
    );
    let panic_err = check_decision_step_catching::<MoveDecision>(&overflow_states, &cmd, &cx)
        .expect_err("overflow on recipient panics");
    assert!(panic_err.is_panic());
    assert_eq!(
        panic_err.kind(),
        &StepViolationKind::Panicked { block: Name::of_static("MoveFunds") }
    );
    assert!(panic_err.story().contains("panicked:"));
}

#[derive(Clone, Debug, PartialEq, Message, Block)]
struct ScaleDeposits {
    factor: i64,
}

impl Rewrite for ScaleDeposits {
    type Aggregate = Wallet;

    fn event(&self, event: &WalletEvent, _: &Envelope<'_>) -> Option<WalletEvent> {
        Some(match event {
            WalletEvent::Deposited { amount } => {
                WalletEvent::Deposited { amount: amount * self.factor }
            }
            other => other.clone(),
        })
    }
}

#[test]
fn rewrite_step_checker_validates_invariants_and_panics() {
    let now = Timestamp::from_millis(0);
    let history = vec![WalletEvent::Deposited { amount: 50 }, WalletEvent::Withdrew { amount: 20 }];

    let after = check_rewrite_step(&ScaleDeposits { factor: 2 }, "w-1", &history, now)
        .expect("doubling deposits keeps balance non-negative");
    assert_eq!(after.balance, 80);

    let inv_err = check_rewrite_step(&ScaleDeposits { factor: 0 }, "w-1", &history, now)
        .expect_err("zeroing deposit leaves negative balance");
    assert_eq!(inv_err.rule(), Some(&RuleId::new("Wallet", "NeverOverdrawn")));
    assert_eq!(
        inv_err.kind(),
        &StepViolationKind::Invariant(RuleId::new("Wallet", "NeverOverdrawn"))
    );
    assert!(inv_err.story().contains("ScaleDeposits"));

    let panic_err =
        check_rewrite_step_catching(&ScaleDeposits { factor: i64::MAX }, "w-1", &history, now)
            .expect_err("multiplying 50 * i64::MAX overflows");
    assert!(panic_err.is_panic());
    assert_eq!(
        panic_err.kind(),
        &StepViolationKind::Panicked { block: Name::of_static("ScaleDeposits") }
    );
    assert!(panic_err.story().contains("panicked:"));
}

#[derive(Debug, Block)]
struct SnapshotWallet;

impl Compaction for SnapshotWallet {
    type Aggregate = Wallet;

    fn rollup(state: &WalletState, _: &str, _: u64) -> Vec<WalletEvent> {
        let mut events = Vec::new();
        if state.balance != 0 {
            events.push(WalletEvent::Deposited { amount: state.balance });
        }
        if state.closed {
            events.push(WalletEvent::Closed);
        }
        events
    }
}

#[derive(Debug, Block)]
struct LossyWalletCompaction;

impl Compaction for LossyWalletCompaction {
    type Aggregate = Wallet;

    fn rollup(state: &WalletState, _: &str, _: u64) -> Vec<WalletEvent> {
        // Bug: forgets to preserve `state.closed`!
        if state.balance != 0 {
            vec![WalletEvent::Deposited { amount: state.balance }]
        } else {
            Vec::new()
        }
    }
}

#[derive(Debug, Block)]
struct PanickingCompaction;

impl Compaction for PanickingCompaction {
    type Aggregate = Wallet;

    fn rollup(_: &WalletState, _: &str, _: u64) -> Vec<WalletEvent> {
        panic!("rollup failed")
    }
}

#[test]
fn compaction_step_checker_validates_losslessness_and_panics() {
    let now = Timestamp::from_millis(0);
    let closed_wallet = WalletState { balance: 75, closed: true };

    let rollup = check_compaction_step::<SnapshotWallet>(&closed_wallet, "w-1", 5, now)
        .expect("lossless snapshot reproduces state");
    assert_eq!(rollup.len(), 2);

    let lossy = check_compaction_step::<LossyWalletCompaction>(&closed_wallet, "w-1", 5, now)
        .expect_err("lossy compaction drops closed flag");
    assert_eq!(lossy.rule(), None);
    assert_eq!(
        lossy.kind(),
        &StepViolationKind::LossyCompaction {
            compaction: Name::of_static("LossyWalletCompaction"),
        }
    );
    assert!(lossy.story().contains("LossyWalletCompaction"));

    let panicked =
        check_compaction_step_catching::<PanickingCompaction>(&closed_wallet, "w-1", 5, now)
            .expect_err("panicking compaction is caught");
    assert!(panicked.is_panic());
    assert_eq!(
        panicked.kind(),
        &StepViolationKind::Panicked { block: Name::of_static("PanickingCompaction") }
    );
    assert!(panicked.story().contains("rollup failed"));
}
