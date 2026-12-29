use alchemy_domain_test::decision::{Decision, DecisionStates, Slot};
use alchemy_domain_test::host::{Host, HostError, SendOptions};
use alchemy_domain_test::model::Services;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Handles, InMemory, Invariant, Message, Model,
    Timestamp, Verify, act, rule,
};
use std::convert::Infallible;

// ============================================================================
// 3. Decisions, Aliasing Slots, enforce_invariants, & Command IDs
// ============================================================================

#[derive(Debug, Block)]
pub(super) struct Acc;

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(super) struct AccState {
    pub(super) balance: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum AccEvent {
    Deposited { amount: i64 },
    Withdrew { amount: i64 },
}

impl Aggregate for Acc {
    type State = AccState;
    type Event = AccEvent;
    type Commands = (Deposit, MultiEventDip);
    fn evolve(s: AccState, e: &AccEvent, _: &Envelope<'_>) -> AccState {
        match e {
            AccEvent::Deposited { amount } => AccState { balance: s.balance + amount },
            AccEvent::Withdrew { amount } => AccState { balance: s.balance - amount },
        }
    }
    fn invariants() -> Vec<Invariant<AccState>> {
        vec![Invariant::new("NonNeg", rule!(|s| s.balance >= 0))]
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = BadAmount)]
pub(super) struct Deposit {
    pub(super) id: String,
    pub(super) amount: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct BadAmount;

impl Handles<Deposit> for Acc {
    fn target(c: &Deposit) -> String {
        c.id.clone()
    }
    fn decide(_: &AccState, c: &Deposit, _: &Cx<'_>) -> Result<Vec<AccEvent>, BadAmount> {
        if c.amount <= 0 {
            return Err(BadAmount);
        }
        Ok(vec![AccEvent::Deposited { amount: c.amount }])
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct MultiEventDip {
    id: String,
    dip: i64,
    restore: i64,
}

impl Handles<MultiEventDip> for Acc {
    fn target(c: &MultiEventDip) -> String {
        c.id.clone()
    }
    fn decide(_: &AccState, c: &MultiEventDip, _: &Cx<'_>) -> Result<Vec<AccEvent>, Infallible> {
        Ok(vec![AccEvent::Withdrew { amount: c.dip }, AccEvent::Deposited { amount: c.restore }])
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct DoubleDebit {
    first: String,
    second: String,
    amount: i64,
}

#[derive(Debug, Block)]
struct DoubleDebitDec;

impl Decision for DoubleDebitDec {
    type Command = DoubleDebit;
    type Reads = (Slot<Acc>, Slot<Acc>);
    fn reads(c: &DoubleDebit) -> (String, String) {
        (c.first.clone(), c.second.clone())
    }
    fn decide((s1, s2): &mut Self::Reads, c: &DoubleDebit, _: &Cx<'_>) -> Result<(), Infallible> {
        // Buggy on purpose when s1 and s2 alias: checks each slot independently!
        if s1.state().balance >= c.amount {
            s1.record(AccEvent::Withdrew { amount: c.amount });
        }
        if s2.state().balance >= c.amount {
            s2.record(AccEvent::Withdrew { amount: c.amount });
        }
        Ok(())
    }
}

#[test]
fn decision_aliasing_slots_fold_both_and_enforce_invariant() {
    let model = Model::builder("AliasM").aggregate(Acc).decision(DoubleDebitDec).build().unwrap();
    let host = Host::builder(model).build().unwrap();
    host.send(Deposit { id: "a".into(), amount: 50 }).unwrap();
    // Both slots point to "a", each sees balance 50 >= 40, both record Withdrew(40)
    host.send(DoubleDebit { first: "a".into(), second: "a".into(), amount: 40 }).unwrap();
    let st = host.state(Acc::at("a")).unwrap();
    let evs = host.events(Acc::at("a")).unwrap();
    assert_eq!(evs.len(), 3, "both aliased slot events must be stored, got {evs:?}");
    assert_eq!(host.version(Acc::at("a")).unwrap(), 3);
    assert_eq!(st.balance, -30, "combined balance must fold both debits: 50 - 40 - 40");

    // Under enforce_invariants, aliased double-debit breaking NonNeg must fail & roll back completely
    let model_enf =
        Model::builder("AliasEnf").aggregate(Acc).decision(DoubleDebitDec).build().unwrap();
    let host_enf = Host::builder(model_enf).enforce_invariants().build().unwrap();
    host_enf.send(Deposit { id: "a".into(), amount: 50 }).unwrap();
    let err = host_enf
        .send(DoubleDebit { first: "a".into(), second: "a".into(), amount: 40 })
        .expect_err("aliased double debit violating NonNeg must fail under enforce_invariants");
    assert!(matches!(err, HostError::Defect(_)));
    assert_eq!(host_enf.state(Acc::at("a")).unwrap().balance, 50);
    assert_eq!(host_enf.version(Acc::at("a")).unwrap(), 1);
}

#[test]
fn decision_atomicity_under_enforce_invariants() {
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct Unbalanced {
        a: String,
        b: String,
    }
    #[derive(Debug, Block)]
    struct UnbalancedDec;
    impl Decision for UnbalancedDec {
        type Command = Unbalanced;
        type Reads = (Slot<Acc>, Slot<Acc>);
        fn reads(c: &Unbalanced) -> (String, String) {
            (c.a.clone(), c.b.clone())
        }
        fn decide((a, b): &mut Self::Reads, _: &Unbalanced, _: &Cx<'_>) -> Result<(), Infallible> {
            a.record(AccEvent::Deposited { amount: 10 });
            b.record(AccEvent::Withdrew { amount: 100 }); // breaks NonNeg
            Ok(())
        }
    }

    let model = Model::builder("AtomM").aggregate(Acc).decision(UnbalancedDec).build().unwrap();
    let host = Host::builder(model).enforce_invariants().build().unwrap();
    let err = host
        .send(Unbalanced { a: "a".into(), b: "b".into() })
        .expect_err("slot 2 breaking invariant must fail decision");
    assert!(matches!(err, HostError::Defect(_)));
    assert_eq!(host.version(Acc::at("a")).unwrap(), 0, "slot 1 must roll back");
    assert_eq!(host.version(Acc::at("b")).unwrap(), 0);
    assert_eq!(host.events(Acc::at("a")).unwrap(), []);
    assert_eq!(host.commits(), []);
}

#[test]
fn multi_event_transient_violation_consistency() {
    let model = Model::builder("DipM").aggregate(Acc).build().unwrap();
    let host = Host::builder(model).enforce_invariants().build().unwrap();
    let res = host.send(MultiEventDip { id: "a".into(), dip: 10, restore: 10 });

    let model_v = Model::builder("DipV").aggregate(Acc).build().unwrap();
    let verify_res = Verify::new(&InMemory::new(model_v))
        .commands([act(MultiEventDip { id: "a".into(), dip: 10, restore: 10 })])
        .depth(1)
        .walks(0, 0)
        .run();

    let step_res = alchemy_domain_test::verify::check_aggregate_step::<Acc, MultiEventDip>(
        &AccState::default(),
        &MultiEventDip { id: "a".into(), dip: 10, restore: 10 },
        &Cx::new(Timestamp::from_millis(0), "c1", &Services::default()),
    );

    // Report mismatch if enforce_invariants, Verify, and check_aggregate_step disagree
    assert_eq!(
        res.is_ok(),
        verify_res.is_ok(),
        "enforce_invariants ({res:?}) and Verify ({}) disagree on transient violation",
        verify_res.is_ok()
    );
    assert_eq!(
        verify_res.is_ok(),
        step_res.is_ok(),
        "Verify ({}) and check_aggregate_step ({}) disagree on transient violation",
        verify_res.is_ok(),
        step_res.is_ok()
    );
}

#[test]
fn command_id_reuse_dedup_and_rejection_retry() {
    let model = Model::builder("IdemM").aggregate(Acc).build().unwrap();
    let host = Host::builder(model).build().unwrap();

    // First send with id "k1" is rejected
    let err = host
        .send_with(Deposit { id: "a".into(), amount: -5 }, SendOptions::id("k1"))
        .expect_err("negative deposit rejected");
    assert!(matches!(err, HostError::Rejected(BadAmount)));

    // Retry same command id "k1" with valid amount
    let r1 = host
        .send_with(Deposit { id: "a".into(), amount: 25 }, SendOptions::id("k1"))
        .expect("retrying a rejected command id should be accepted");
    assert_eq!(r1.commits[0].version, 1);

    // Replaying exact same accepted command is deduplicated (same receipt, no new event)
    let r2 = host
        .send_with(Deposit { id: "a".into(), amount: 25 }, SendOptions::id("k1"))
        .expect("exact replay should deduplicate");
    assert_eq!(r2, r1);
    assert_eq!(host.version(Acc::at("a")).unwrap(), 1);

    // Reusing "k1" for different payload -> CommandIdReused
    let err = host
        .send_with(Deposit { id: "a".into(), amount: 99 }, SendOptions::id("k1"))
        .expect_err("different payload with same command id must fail");
    assert!(matches!(err, HostError::CommandIdReused(_)));

    // Aggregate receipts are scoped per instance stream (Acc/a vs Acc/b)
    let r_other = host
        .send_with(Deposit { id: "b".into(), amount: 25 }, SendOptions::id("k1"))
        .expect("same command id on different instance is independent");
    assert_eq!(r_other.commits[0].stream.key(), "b");

    // receipt() lookup
    let rcpt = host.receipt(Deposit { id: "a".into(), amount: 25 }, "k1").unwrap();
    assert_eq!(rcpt, Some(r1));
    assert_eq!(host.receipt(Deposit { id: "a".into(), amount: 25 }, "missing").unwrap(), None);
}

#[test]
fn decision_check_step_aliasing_parity() {
    let st = AccState { balance: 50 };
    let cmd = DoubleDebit { first: "a".into(), second: "a".into(), amount: 40 };
    let res = alchemy_domain_test::verify::check_decision_step::<DoubleDebitDec>(
        &DecisionStates::<DoubleDebitDec>::from((st.clone(), st)),
        &cmd,
        &Cx::new(Timestamp::from_millis(0), "c1", &Services::default()),
    );
    assert!(
        res.is_err(),
        "check_decision_step missed invariant violation on aliased Decision slots (50 - 40 - 40 = -30)"
    );
}
