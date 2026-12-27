use alchemy_domain_test::aggregate::Transition;
use alchemy_domain_test::host::{Host, HostError, block_on};
use alchemy_domain_test::saga::{Executes, Operation, Saga};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Exit, Handles, Invariant, Message, Model,
    rule, story,
};
use bank_domain::*;
use std::convert::Infallible;

#[derive(Clone, Debug, Default, PartialEq, Message)]
struct BucketState {
    level: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
enum BucketEvent {
    Adjusted { to: i64 },
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct SetLevel {
    id: String,
    to: i64,
}

#[derive(Debug, Block)]
struct Bucket;

impl Aggregate for Bucket {
    type State = BucketState;
    type Event = BucketEvent;
    type Commands = SetLevel;
    fn evolve(_: BucketState, event: &BucketEvent, _: &Envelope<'_>) -> BucketState {
        let BucketEvent::Adjusted { to } = event;
        BucketState { level: *to }
    }
    fn invariants() -> Vec<Invariant<BucketState>> {
        vec![Invariant::new("NonNegative", rule!(|state| state.level >= 0))]
    }
    fn transitions() -> Vec<Transition<Self>> {
        vec![Transition::new(
            "StepAtMostTen",
            rule!(|step| (step.after().level - step.before().level).abs() <= 10),
        )]
    }
}

impl Handles<SetLevel> for Bucket {
    fn target(cmd: &SetLevel) -> String {
        cmd.id.clone()
    }
    fn decide(_: &BucketState, cmd: &SetLevel, _: &Cx<'_>) -> Result<Vec<BucketEvent>, Infallible> {
        Ok(vec![BucketEvent::Adjusted { to: cmd.to }])
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
struct BoomOp;

impl Operation for BoomOp {
    const SYSTEM: &'static str = "Boom";
    const NAME: &'static str = "fail";
    type Output = ();
    type Error = Infallible;
}

#[derive(Debug, Saga)]
struct BoomSaga;

impl Executes<BoomSaga> for BoomSaga {
    async fn run(&self, cx: Effects, _: String, (): ()) -> Result<(), Infallible> {
        let _ = cx.call(BoomOp).await;
        Ok(())
    }
}

fn bucket_model() -> Model {
    Model::builder("Buckets")
        .aggregate(Bucket)
        .saga(BoomSaga, |_| BoomSaga)
        .invariant(
            "TotalAtMostFifteen",
            rule!(|world| world.instances(Bucket).map(|(_, b)| b.level).sum::<i64>() <= 15),
        )
        .relation("LevelsEqual", (Bucket, Bucket), rule!(|(a, b)| a.state.level == b.state.level))
        .build()
        .unwrap()
}

#[test]
#[story]
fn settle_strict_catches_unhandled_policy_defect_and_advances_cursor() {
    let host = Host::builder(bank().unwrap())
        .adapter_exit::<Refund, _, _>(|_| async { Exit::Die("the processor is down".into()) })
        .build()
        .unwrap();
    host.send(RecordSettlement { account_id: "a-9", settlement_id: "s-1", amount: 40 }).unwrap();
    let Err(HostError::Defect(defect)) = block_on(host.settle_strict()) else {
        panic!("expected strict settle to fail on policy defect");
    };
    assert_eq!(
        defect.message(),
        "what it set off failed: policy SettlementRefund ← SettlementOnClosedAccount (Account/a-9#1) died: the processor is down"
    );
    assert!(host.check_rules().is_ok());

    let saga_host = Host::builder(bucket_model())
        .adapter_exit::<BoomOp, _, _>(|_| async { Exit::Die("saga boom".into()) })
        .build()
        .unwrap();
    saga_host.start(BoomSaga, "run-1", ()).unwrap();
    let Err(HostError::Defect(saga_defect)) = block_on(saga_host.settle_strict()) else {
        panic!("expected strict settle to fail on saga death");
    };
    assert_eq!(
        saga_defect.message(),
        "what it set off failed: saga BoomSaga run run-1 died with saga boom"
    );
    assert!(saga_host.check_rules().is_ok());
}

#[test]
#[story]
fn check_rules_catches_unsettled_state_and_broken_invariants_relations_and_transitions() {
    let host = Host::builder(bucket_model()).build().unwrap();
    host.schedule(SetLevel { id: "a", to: 5 }, std::time::Duration::ZERO).unwrap();
    let Err(HostError::Defect(unsettled)) = host.check_rules() else {
        panic!("expected unsettled host error");
    };
    assert_eq!(
        unsettled.message(),
        "cannot check rules while work is ready to run: settle the host first"
    );
    block_on(host.settle_strict()).unwrap();

    host.send(SetLevel { id: "b", to: 4 }).unwrap();
    let Err(HostError::Defect(relation)) = block_on(host.settle_strict()) else {
        panic!("expected broken relation");
    };
    assert_eq!(
        relation.message(),
        "Buckets.LevelsEqual (relation) is broken: it does not hold with nothing left to react"
    );

    let host_inv = Host::builder(bucket_model()).build().unwrap();
    host_inv.send(SetLevel { id: "a", to: 8 }).unwrap();
    host_inv.send(SetLevel { id: "b", to: 8 }).unwrap();
    let Err(HostError::Defect(model_inv)) = block_on(host_inv.settle_strict()) else {
        panic!("expected broken model invariant");
    };
    assert_eq!(
        model_inv.message(),
        "Buckets.TotalAtMostFifteen (model invariant) is broken: it does not hold with nothing left to react"
    );

    let host_agg = Host::builder(bucket_model()).build().unwrap();
    host_agg.send(SetLevel { id: "a", to: -1 }).unwrap();
    let Err(HostError::Defect(agg_inv)) = block_on(host_agg.settle_strict()) else {
        panic!("expected broken aggregate invariant");
    };
    assert_eq!(
        agg_inv.message(),
        "Bucket.NonNegative (invariant) is broken: Bucket/a is BucketState { level: -1 }"
    );

    let host_trans = Host::builder(bucket_model()).enforce_invariants().build().unwrap();
    host_trans.send(SetLevel { id: "a", to: 12 }).unwrap();
    let Err(HostError::Defect(trans)) = block_on(host_trans.settle_strict()) else {
        panic!("expected broken aggregate transition");
    };
    assert_eq!(
        trans.message(),
        "Bucket.StepAtMostTen (transition) is broken: SetLevel { id: \"a\", to: 12 } went from Bucket/a BucketState { level: 0 } to Bucket/a BucketState { level: 12 }"
    );
}
