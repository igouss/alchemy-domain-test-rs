use alchemy_domain_test::decision::{Decision, Slot};
use alchemy_domain_test::host::{Host, HostError, SendOptions, block_on};
use alchemy_domain_test::projection::{Batches, Projection, Projects, Rewrites, Rewritten};
use alchemy_domain_test::rewrite::{Compaction, Compacts, Rewrite, RewriteOptions};
use alchemy_domain_test::stream::{Stream, StreamWrites};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Defect, Envelope, Fold, Folds, Handles, Invariant, Message,
    Model, View, rule,
};
use proptest::prelude::*;
use std::convert::Infallible;

// 5. Stateful differential traces: Host vs Story/InMemory + Decision aliasing
// ----------------------------------------------------------------------------

#[derive(Debug, Block)]
struct Ledger;
#[derive(Clone, Debug, Default, PartialEq, Message)]
struct LedgerState {
    balance: i64,
    ops: u64,
    memo: String,
}
#[derive(Clone, Debug, PartialEq, Message)]
enum LedgerEvent {
    Deposited(i64),
    Withdrew(i64),
    Snapshotted { balance: i64, ops: u64, memo: String },
}
impl Aggregate for Ledger {
    type State = LedgerState;
    type Event = LedgerEvent;
    type Commands = (LDeposit, LWithdraw);
    fn evolve(s: LedgerState, e: &LedgerEvent, _: &Envelope<'_>) -> LedgerState {
        match e {
            LedgerEvent::Deposited(n) => {
                LedgerState { balance: s.balance + n, ops: s.ops + 1, memo: s.memo }
            }
            LedgerEvent::Withdrew(n) => {
                LedgerState { balance: s.balance - n, ops: s.ops + 1, memo: s.memo }
            }
            LedgerEvent::Snapshotted { balance, ops, memo } => {
                LedgerState { balance: *balance, ops: *ops, memo: memo.clone() }
            }
        }
    }
    fn invariants() -> Vec<Invariant<LedgerState>> {
        vec![Invariant::new("NonNeg", rule!(|s| s.balance >= 0))]
    }
}
#[derive(Clone, Debug, PartialEq, Message, Command)]
struct LDeposit {
    id: String,
    amount: i64,
}
#[derive(Clone, Debug, PartialEq, Message)]
struct LOverdraft;
#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = LOverdraft)]
struct LWithdraw {
    id: String,
    amount: i64,
}
impl Handles<LDeposit> for Ledger {
    fn target(c: &LDeposit) -> String {
        c.id.clone()
    }
    fn decide(_: &LedgerState, c: &LDeposit, _: &Cx<'_>) -> Result<Vec<LedgerEvent>, Infallible> {
        Ok(vec![LedgerEvent::Deposited(c.amount)])
    }
}
impl Handles<LWithdraw> for Ledger {
    fn target(c: &LWithdraw) -> String {
        c.id.clone()
    }
    fn decide(s: &LedgerState, c: &LWithdraw, _: &Cx<'_>) -> Result<Vec<LedgerEvent>, LOverdraft> {
        if s.balance < c.amount {
            return Err(LOverdraft);
        }
        Ok(vec![LedgerEvent::Withdrew(c.amount)])
    }
}
#[derive(Clone, Debug, PartialEq, Message, Block)]
struct ZeroDeposits;
impl Rewrite for ZeroDeposits {
    type Aggregate = Ledger;
    fn event(&self, e: &LedgerEvent, _: &Envelope<'_>) -> Option<LedgerEvent> {
        Some(match e {
            LedgerEvent::Snapshotted { balance, ops, .. } => {
                LedgerEvent::Snapshotted { balance: *balance, ops: *ops, memo: String::new() }
            }
            other => other.clone(),
        })
    }
}
#[derive(Debug, Block)]
struct SnapLedger;
impl Compaction for SnapLedger {
    type Aggregate = Ledger;
    fn rollup(s: &LedgerState, _: &str, _: u64) -> Vec<LedgerEvent> {
        vec![LedgerEvent::Snapshotted { balance: s.balance, ops: s.ops, memo: s.memo.clone() }]
    }
}
impl Compacts<SnapLedger> for SnapLedger {}

#[derive(Debug, View)]
#[view(sources(Ledger), state = i64)]
struct LedgerBal;
impl Folds<Ledger> for LedgerBal {
    fn fold(s: i64, f: &Fold<'_, Ledger>) -> i64 {
        match f.event {
            LedgerEvent::Deposited(n) => s + n,
            LedgerEvent::Withdrew(n) => s - n,
            LedgerEvent::Snapshotted { balance, .. } => *balance,
        }
    }
}

#[derive(Debug, Stream)]
#[stream(event = LedgerEvent)]
struct LedgerStream;
#[derive(Debug, Projection)]
#[projection(sources(Ledger), rewrites(Ledger), writes(LedgerStream), batches)]
struct LedgerProj;
impl Projects<Ledger> for LedgerProj {
    fn project(&mut self, f: &Fold<'_, Ledger>, out: &mut StreamWrites) -> Result<(), Defect> {
        out.append(LedgerStream, f.event.clone());
        Ok(())
    }
}
impl Rewrites<Ledger> for LedgerProj {
    fn rewrite(&mut self, r: &Rewritten<'_, Ledger>, out: &mut StreamWrites) -> Result<(), Defect> {
        if let Some(ev) = r.change.after() {
            out.append(LedgerStream, ev.clone());
        }
        Ok(())
    }
}
impl Batches for LedgerProj {
    fn flush(&mut self) -> Result<(), Defect> {
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = LOverdraft)]
struct Transfer {
    from: String,
    to: String,
    amount: i64,
}
#[derive(Debug, Block)]
struct TransferDec;
impl Decision for TransferDec {
    type Command = Transfer;
    type Reads = (Slot<Ledger>, Slot<Ledger>);
    fn reads(c: &Transfer) -> (String, String) {
        (c.from.clone(), c.to.clone())
    }
    fn decide((from, to): &mut Self::Reads, c: &Transfer, _: &Cx<'_>) -> Result<(), LOverdraft> {
        if from.state().balance < c.amount {
            return Err(LOverdraft);
        }
        from.record(LedgerEvent::Withdrew(c.amount));
        to.record(LedgerEvent::Deposited(c.amount));
        Ok(())
    }
}

#[derive(Clone, Debug)]
enum Op {
    Deposit { id: usize, amount: i64 },
    Withdraw { id: usize, amount: i64 },
    Transfer { from: usize, to: usize, amount: i64 },
    Rewrite { id: usize },
    Compact { id: usize },
}

fn arb_op() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0usize..2, 0i64..=50).prop_map(|(id, amount)| Op::Deposit { id, amount }),
        (0usize..2, 0i64..=50).prop_map(|(id, amount)| Op::Withdraw { id, amount }),
        (0usize..2, 0usize..2, 0i64..=30).prop_map(|(from, to, amount)| Op::Transfer {
            from,
            to,
            amount
        }),
        (0usize..2).prop_map(|id| Op::Rewrite { id }),
        (0usize..2).prop_map(|id| Op::Compact { id }),
    ]
}

fn build_ledger_model() -> Model {
    Model::builder("LedgerPropM")
        .aggregate(Ledger)
        .decision(TransferDec)
        .view(LedgerBal)
        .stream(LedgerStream)
        .projection_in_batches(2, |_| LedgerProj)
        .rewrite::<ZeroDeposits>()
        .compaction(SnapLedger, |_| SnapLedger)
        .build()
        .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 200, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn prop_differential_host_vs_reference_model(ops in prop::collection::vec(arb_op(), 1..=12)) {
        let host = Host::builder(build_ledger_model()).enforce_invariants().build().unwrap();
        let mut ref_bal = [0i64, 0i64];
        let mut ref_ops = [0u64, 0u64];
        let ids = ["a0", "a1"];
        let mut rew_seq = 0usize;

        for op in ops {
            match op {
                Op::Deposit { id, amount } => {
                    let rcpt = host.send(LDeposit { id: ids[id].into(), amount }).unwrap();
                    ref_bal[id] += amount;
                    ref_ops[id] += 1;
                    prop_assert_eq!(rcpt.events_of(Ledger).len(), 1);
                }
                Op::Withdraw { id, amount } => {
                    let res = host.send(LWithdraw { id: ids[id].into(), amount });
                    if ref_bal[id] >= amount {
                        prop_assert!(res.is_ok());
                        ref_bal[id] -= amount;
                        ref_ops[id] += 1;
                    } else {
                        prop_assert!(matches!(res, Err(HostError::Rejected(LOverdraft))));
                    }
                }
                Op::Transfer { from, to, amount } => {
                    let res = host.send(Transfer {
                        from: ids[from].into(),
                        to: ids[to].into(),
                        amount,
                    });
                    if ref_bal[from] >= amount {
                        prop_assert!(res.is_ok());
                        ref_bal[from] -= amount;
                        ref_bal[to] += amount;
                        ref_ops[from] += 1;
                        ref_ops[to] += 1;
                    } else {
                        prop_assert!(matches!(res, Err(HostError::Rejected(LOverdraft))));
                    }
                }
                Op::Rewrite { id } => {
                    rew_seq += 1;
                    let res = host.rewrite_with(
                        Ledger::at(ids[id]),
                        ZeroDeposits,
                        RewriteOptions::id(format!("rw-{rew_seq}")),
                        &alchemy_domain_test::host::Caller::new(),
                    );
                    match res {
                        Ok(rcpt) => {
                            // Sync reference from host only when accepted (rewrite may be refused by NonNeg)
                            let st = host.state(Ledger::at(ids[id])).unwrap();
                            prop_assert!(st.balance >= 0);
                            ref_bal[id] = st.balance;
                            ref_ops[id] = st.ops;
                            host.rewritten(&rcpt).unwrap();
                        }
                        Err(HostError::InvariantBroken(_)) => {
                            // State unchanged!
                        }
                        Err(other) => prop_assert!(false, "unexpected rewrite error: {other:?}"),
                    }
                }
                Op::Compact { id } => {
                    let rcpt = host.compact(Ledger::at(ids[id]), SnapLedger).unwrap();
                    prop_assert_eq!(rcpt.stream.key(), ids[id]);
                }
            }
            block_on(host.settle()).unwrap();
            for i in 0..2 {
                let st = host.state(Ledger::at(ids[i])).unwrap();
                prop_assert_eq!(st.balance, ref_bal[i]);
                prop_assert_eq!(st.ops, ref_ops[i]);
                if ref_ops[i] > 0 {
                    prop_assert_eq!(host.view(LedgerBal, ids[i]).unwrap(), Some(ref_bal[i]));
                }
            }
        }
        // Check idempotency of last deposit replay with named command id
        let _ = host.send_with(LDeposit { id: "a0".into(), amount: 1 }, SendOptions::id("idem-end"));
        let r_again = host.send_with(LDeposit { id: "a0".into(), amount: 1 }, SendOptions::id("idem-end"));
        prop_assert!(r_again.is_ok());
        let r_diff = host.send_with(LDeposit { id: "a0".into(), amount: 2 }, SendOptions::id("idem-end"));
        prop_assert!(matches!(r_diff, Err(HostError::CommandIdReused(_))));
    }
}
