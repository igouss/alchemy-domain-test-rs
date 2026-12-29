//! Rug #8b: Pins same-type argument swap sites that AST mutation tools cannot synthesize.

use alchemy_domain_test::aggregate::Transition;
use alchemy_domain_test::decision::{Decision, Slot};
use alchemy_domain_test::host::{Host, HostError, SendOptions};
use alchemy_domain_test::rewrite::{Batch, Compaction, Compacts};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Defect, Effects, Envelope, Handles, Message, Model, Policy,
    Reacts, Timestamp, Trigger, rule,
};
use std::cell::RefCell;
use std::convert::Infallible;
use std::rc::Rc;

#[derive(Debug, Block)]
struct SwapAgg;

#[derive(Clone, Debug, Default, PartialEq, Message)]
struct SwapState {
    value: i64,
    id: String,
    stream: String,
    command_id: String,
    correlation_id: String,
    step_before: i64,
    step_after: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
enum SwapEv {
    Recorded { value: i64 },
    Rolled { state: SwapState },
}

impl Aggregate for SwapAgg {
    type State = SwapState;
    type Event = SwapEv;
    type Commands = SetVal;
    fn evolve(_: SwapState, e: &SwapEv, env: &Envelope<'_>) -> SwapState {
        match e {
            SwapEv::Recorded { value } => SwapState {
                value: *value,
                id: env.id.to_string(),
                stream: env.stream.to_string(),
                command_id: env.command_id.to_string(),
                correlation_id: env.correlation_id.to_string(),
                step_before: 0,
                step_after: 0,
            },
            SwapEv::Rolled { state } => state.clone(),
        }
    }
    fn transitions() -> Vec<Transition<SwapAgg>> {
        vec![Transition::new(
            "BeforeLessThanAfter",
            rule!(|step| step.before().value < step.after().value),
        )]
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct SetVal {
    id: String,
    value: i64,
}

impl Handles<SetVal> for SwapAgg {
    fn target(c: &SetVal) -> String {
        c.id.clone()
    }
    fn decide(_: &SwapState, c: &SetVal, _: &Cx<'_>) -> Result<Vec<SwapEv>, Infallible> {
        Ok(vec![SwapEv::Recorded { value: c.value }])
    }
}

#[derive(Debug, Block)]
struct SwapCompact;
struct SwapArchive(Rc<RefCell<Vec<(String, String)>>>);

impl Compaction for SwapCompact {
    type Aggregate = SwapAgg;
    fn rollup(s: &SwapState, _: &str, _: u64) -> Vec<SwapEv> {
        vec![SwapEv::Rolled { state: s.clone() }]
    }
}

impl Compacts<SwapCompact> for SwapArchive {
    fn archive(&self, batch: &Batch<'_, SwapAgg>) -> Result<(), Defect> {
        self.0.borrow_mut().push((batch.id.to_string(), batch.stream.to_string()));
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct PairWrite {
    first: String,
    second: String,
}

#[derive(Debug, Block)]
struct PairDec;
impl Decision for PairDec {
    type Command = PairWrite;
    type Reads = (Slot<SwapAgg>, Slot<SwapAgg>);
    fn reads(c: &PairWrite) -> (String, String) {
        (c.first.clone(), c.second.clone())
    }
    fn decide((a, b): &mut Self::Reads, _: &PairWrite, _: &Cx<'_>) -> Result<(), Infallible> {
        a.record(SwapEv::Recorded { value: 111 });
        b.record(SwapEv::Recorded { value: 222 });
        Ok(())
    }
}

#[derive(Debug, Block)]
struct TriggerAgg;
#[derive(Clone, Debug, PartialEq, Message)]
enum TriggerEv {
    Fired,
}
impl Aggregate for TriggerAgg {
    type State = ();
    type Event = TriggerEv;
    type Commands = FireTrigger;
    fn evolve((): (), _: &TriggerEv, _: &Envelope<'_>) {}
}
#[derive(Clone, Debug, PartialEq, Message, Command)]
struct FireTrigger;
impl Handles<FireTrigger> for TriggerAgg {
    fn target(_: &FireTrigger) -> String {
        "t1".into()
    }
    fn decide((): &(), _: &FireTrigger, _: &Cx<'_>) -> Result<Vec<TriggerEv>, Infallible> {
        Ok(vec![TriggerEv::Fired])
    }
}
#[derive(Debug, Policy)]
#[policy(sources(TriggerAgg))]
struct ForwardPolicy;
impl Reacts<TriggerAgg> for ForwardPolicy {
    async fn react(&self, fx: Effects, _: Trigger<TriggerAgg>) {
        let _ = fx.send_as("child-cmd", SetVal { id: "inst-42".into(), value: 10 }).await;
    }
}

#[test]
fn envelope_batch_clock_step_and_decision_slot_swaps_are_pinned() {
    let archived = Rc::new(RefCell::new(Vec::new()));
    let arch = archived.clone();
    let model = Model::builder("SwapM")
        .aggregate(TriggerAgg)
        .aggregate(SwapAgg)
        .policy(|_| ForwardPolicy)
        .decision(PairDec)
        .compaction(SwapCompact, move |_| SwapArchive(arch.clone()))
        .build()
        .unwrap();
    let start = Timestamp::from_millis(5_000);
    let earlier = Timestamp::from_millis(1_000);
    let host = Host::builder(model).start(start).enforce_invariants().build().unwrap();

    host.send_with(FireTrigger, SendOptions::id("root-cmd")).unwrap();
    alchemy_domain_test::host::block_on(host.settle()).unwrap();
    let st = host.state(SwapAgg::at("inst-42")).unwrap();
    assert_eq!(st.id, "inst-42");
    assert_eq!(st.stream, "SwapAgg/inst-42");
    assert_eq!(st.command_id, "child-cmd");
    assert_eq!(st.correlation_id, "root-cmd");

    // ClockMovedBack keeps `now` and `at` distinct
    let Err(HostError::ClockMovedBack { now, at }) = host.set_clock(earlier) else {
        panic!("expected ClockMovedBack");
    };
    assert_eq!((now, at), (start, earlier));

    // Compaction Batch keeps `id` and `stream` distinct
    host.compact(SwapAgg::at("inst-42"), SwapCompact).unwrap();
    assert_eq!(*archived.borrow(), vec![("inst-42".to_string(), "SwapAgg/inst-42".to_string())]);

    // Decision slot ordering keeps slot 0 vs slot 1 distinct
    host.send(PairWrite { first: "left".into(), second: "right".into() }).unwrap();
    assert_eq!(host.state(SwapAgg::at("left")).unwrap().value, 111);
    assert_eq!(host.state(SwapAgg::at("right")).unwrap().value, 222);

    // Transition step.before vs step.after catches decrease
    host.send(SetVal { id: "inst-42".into(), value: 5 }).unwrap();
    let err = host.check_rules().unwrap_err().to_string();
    assert!(err.contains("BeforeLessThanAfter"), "expected transition violation: {err}");
}
