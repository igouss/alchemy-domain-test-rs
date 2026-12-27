use alchemy_domain_test::decision::{Decision, DecisionStep, DecisionTransition, Slot};
use alchemy_domain_test::story::{ScriptStep, Violation};
use alchemy_domain_test::verify::{HoldOutcome, Rule, RuleId, Sequence, Standing};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Handles, InMemory, Invariant, Message, Model, Story,
    Verify, act, rule, story,
};
use std::convert::Infallible;

#[derive(Clone, Debug, Default, PartialEq, Message)]
enum GateState {
    #[default]
    Empty,
    Initialized,
    Polished,
    Executing,
    NodeDefined {
        value: i64,
    },
}

#[derive(Clone, Debug, PartialEq, Message)]
enum GateEvent {
    Initialized,
    Polished,
    EnteredExecution,
    NodeDefined,
    ValueUpdated { to: i64 },
}

#[derive(Debug, Block)]
struct Pipeline;

impl Aggregate for Pipeline {
    type State = GateState;
    type Event = GateEvent;
    type Commands = (InitGate, PolishDag, EnterExecution, DefineNode, BumpValue);
    fn evolve(_: GateState, event: &GateEvent, _: &Envelope<'_>) -> GateState {
        match event {
            GateEvent::Initialized => GateState::Initialized,
            GateEvent::Polished => GateState::Polished,
            GateEvent::EnteredExecution => GateState::Executing,
            GateEvent::NodeDefined => GateState::NodeDefined { value: 0 },
            GateEvent::ValueUpdated { to } => GateState::NodeDefined { value: *to },
        }
    }
    fn invariants() -> Vec<Invariant<GateState>> {
        vec![Invariant::new(
            "NeverNegativeNode",
            rule!(|state| !matches!(state, GateState::NodeDefined { value } if *value < 0)),
        )]
    }
}

macro_rules! gate_cmd {
    ($name:ident, $from:pat, $event:expr) => {
        #[derive(Clone, Debug, PartialEq, Message, Command)]
        struct $name {
            id: String,
        }

        impl Handles<$name> for Pipeline {
            fn target(cmd: &$name) -> String {
                cmd.id.clone()
            }
            fn decide(
                state: &GateState,
                _: &$name,
                _: &Cx<'_>,
            ) -> Result<Vec<GateEvent>, Infallible> {
                if matches!(state, $from) { Ok(vec![$event]) } else { Ok(vec![]) }
            }
        }
    };
}

gate_cmd!(InitGate, GateState::Empty, GateEvent::Initialized);
gate_cmd!(PolishDag, GateState::Initialized, GateEvent::Polished);
gate_cmd!(EnterExecution, GateState::Polished, GateEvent::EnteredExecution);
gate_cmd!(DefineNode, GateState::Executing, GateEvent::NodeDefined);

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct BumpValue {
    id: String,
    by: i64,
}

impl Handles<BumpValue> for Pipeline {
    fn target(cmd: &BumpValue) -> String {
        cmd.id.clone()
    }
    fn decide(
        state: &GateState,
        cmd: &BumpValue,
        _: &Cx<'_>,
    ) -> Result<Vec<GateEvent>, Infallible> {
        match state {
            GateState::NodeDefined { value } => {
                Ok(vec![GateEvent::ValueUpdated { to: value + cmd.by }])
            }
            _ => Ok(vec![]),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
struct MirrorState {
    value: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
enum MirrorEvent {
    Synced { to: i64 },
}

#[derive(Debug, Block)]
struct Mirror;

impl Aggregate for Mirror {
    type State = MirrorState;
    type Event = MirrorEvent;
    type Commands = ();
    fn evolve(_: MirrorState, event: &MirrorEvent, _: &Envelope<'_>) -> MirrorState {
        let MirrorEvent::Synced { to } = event;
        MirrorState { value: *to }
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct SyncStep {
    pipeline: String,
    mirror: String,
    delta: i64,
}

#[derive(Debug)]
struct SyncDecision;

impl Decision for SyncDecision {
    type Command = SyncStep;
    type Reads = (Slot<Pipeline>, Slot<Mirror>);
    fn reads(cmd: &SyncStep) -> (String, String) {
        (cmd.pipeline.clone(), cmd.mirror.clone())
    }
    fn decide(
        (pipe, mirror): &mut Self::Reads,
        cmd: &SyncStep,
        _: &Cx<'_>,
    ) -> Result<(), Infallible> {
        if let GateState::NodeDefined { value } = pipe.state() {
            let next = value + cmd.delta;
            pipe.record(GateEvent::ValueUpdated { to: next });
            mirror.record(MirrorEvent::Synced { to: next });
        }
        Ok(())
    }
    fn transitions() -> Vec<DecisionTransition<Self>> {
        vec![DecisionTransition::new(
            "StepBelowTen",
            rule!(|step: &DecisionStep<'_, Self>| {
                match step.after().0.state() {
                    GateState::NodeDefined { value } => *value < 10,
                    _ => true,
                }
            }),
        )]
    }
}

fn pipeline_model() -> InMemory {
    let model = Model::builder("Gated")
        .aggregate(Pipeline)
        .aggregate(Mirror)
        .decision(SyncDecision)
        .relation(
            "MirrorMatchesPipeline",
            (Pipeline, Mirror),
            rule!(|(pipe, mirror)| match pipe.state {
                GateState::NodeDefined { value } => *value == mirror.state.value,
                _ => true,
            }),
        )
        .build()
        .unwrap();
    InMemory::new(model)
}

#[test]
#[story]
fn preamble_and_given_reach_gated_decision_transition_at_depth_two() {
    let model = pipeline_model();
    let steady = [act(SyncStep { pipeline: "p-1", mirror: "m-1", delta: 6 })];

    let unseeded =
        Verify::new(&model).commands(steady.clone()).depth(2).walks(0, 0).run().expect_err(
            "without seeding, depth(2) cannot pass four gates so gated rules stay unseen",
        );
    let trans_id = RuleId::new("SyncStep", "StepBelowTen");
    let unseeded_trans = unseeded.report().rule(&trans_id).expect("decision transition in report");
    assert_eq!(unseeded_trans.standing(), Standing::Unseen);

    let failed_preamble = Verify::new(&model)
        .preamble([
            act(InitGate { id: "p-1" }),
            act(PolishDag { id: "p-1" }),
            act(EnterExecution { id: "p-1" }),
            act(DefineNode { id: "p-1" }),
        ])
        .commands(steady.clone())
        .depth(2)
        .walks(0, 0)
        .run()
        .expect_err("preamble reaches the gated decision transition");
    let rule = failed_preamble.report().rule(&trans_id).expect("transition in report");
    assert_eq!(rule.standing(), Standing::Broken);
    let Rule::Hold { outcome: HoldOutcome::Broken { breach, .. }, .. } = rule else {
        panic!("expected broken hold");
    };
    let Sequence::Model { steps, .. } = breach.sequence() else {
        panic!("expected model sequence");
    };
    assert_eq!(steps[0], ScriptStep::When("InitGate { id: \"p-1\" }".to_string()));
    assert!(
        steps.iter().any(|s| *s == ScriptStep::When("DefineNode { id: \"p-1\" }".to_string())),
        "steps: {steps:?}"
    );

    let failed_given = Verify::new(&model)
        .given(
            Pipeline::at("p-1"),
            [
                GateEvent::Initialized,
                GateEvent::Polished,
                GateEvent::EnteredExecution,
                GateEvent::NodeDefined,
            ],
        )
        .commands(steady)
        .depth(2)
        .walks(0, 0)
        .run()
        .expect_err("given reaches the gated decision transition");
    let given_rule = failed_given.report().rule(&trans_id).expect("transition in report");
    assert_eq!(given_rule.standing(), Standing::Broken);
    let Rule::Hold { outcome: HoldOutcome::Broken { breach: given_breach, .. }, .. } = given_rule
    else {
        panic!("expected broken hold");
    };
    let Sequence::Model { steps: given_steps, .. } = given_breach.sequence() else {
        panic!("expected model sequence");
    };
    assert_eq!(
        given_steps[0],
        ScriptStep::Given {
            aggregate: "Pipeline".to_string(),
            target: "p-1".to_string(),
            events: vec![
                "GateEvent::Initialized".to_string(),
                "GateEvent::Polished".to_string(),
                "GateEvent::EnteredExecution".to_string(),
                "GateEvent::NodeDefined".to_string(),
            ],
        }
    );
    let expected_given_story = concat!(
        "Story::new()\n",
        "    .given(&Pipeline::at(\"p-1\"), [GateEvent::Initialized, GateEvent::Polished, GateEvent::EnteredExecution, GateEvent::NodeDefined])\n",
        "    .when(SyncStep { pipeline: \"p-1\", mirror: \"m-1\", delta: 6 })\n",
        "    .then(&Mirror::at(\"m-1\"), [MirrorEvent::Synced { to: 6 }])\n",
        "    .then(&Pipeline::at(\"p-1\"), [GateEvent::ValueUpdated { to: 6 }])\n",
        "    .when(SyncStep { pipeline: \"p-1\", mirror: \"m-1\", delta: 6 })\n",
        "    .then(&Mirror::at(\"m-1\"), [MirrorEvent::Synced { to: 12 }])\n",
        "    .then(&Pipeline::at(\"p-1\"), [GateEvent::ValueUpdated { to: 12 }])\n",
        "    .holds_rule(\"SyncStep\", \"StepBelowTen\")",
    );
    assert_eq!(given_breach.sequence().to_string(), expected_given_story);
    check_replayed_given_story(&model, expected_given_story);
}

#[story]
fn check_replayed_given_story(model: &InMemory, expected_given_story: &str) {
    let pasted = Story::new()
        .given(
            Pipeline::at("p-1"),
            [
                GateEvent::Initialized,
                GateEvent::Polished,
                GateEvent::EnteredExecution,
                GateEvent::NodeDefined,
            ],
        )
        .when(SyncStep { pipeline: "p-1", mirror: "m-1", delta: 6 })
        .then(Mirror::at("m-1"), [MirrorEvent::Synced { to: 6 }])
        .then(Pipeline::at("p-1"), [GateEvent::ValueUpdated { to: 6 }])
        .when(SyncStep { pipeline: "p-1", mirror: "m-1", delta: 6 })
        .then(Mirror::at("m-1"), [MirrorEvent::Synced { to: 12 }])
        .then(Pipeline::at("p-1"), [GateEvent::ValueUpdated { to: 12 }])
        .holds_rule("SyncStep", "StepBelowTen");
    assert_eq!(pasted.to_string(), expected_given_story);
    let replayed = pasted
        .outcome_on(model)
        .expect_err("pasted counterexample reproduces the broken transition");
    assert_eq!(
        replayed.reason(),
        "Holds: SyncStep.StepBelowTen (transition) is broken after step 5: SyncStep { pipeline: \"p-1\", mirror: \"m-1\", delta: 6 } went from Pipeline/p-1 GateState::NodeDefined { value: 6 }, Mirror/m-1 MirrorState { value: 6 } to Pipeline/p-1 GateState::NodeDefined { value: 12 }, Mirror/m-1 MirrorState { value: 12 }"
    );
}

#[test]
#[story]
fn given_still_checks_aggregate_invariants_and_relations() {
    let model = pipeline_model();

    let broken_inv = Verify::new(&model)
        .given(Pipeline::at("p-1"), [GateEvent::NodeDefined, GateEvent::ValueUpdated { to: -1 }])
        .commands([act(BumpValue { id: "p-1", by: 1 })])
        .depth(1)
        .walks(0, 0)
        .run()
        .expect_err("invalid given breaks aggregate invariant");
    let inv_id = RuleId::new("Pipeline", "NeverNegativeNode");
    let inv = broken_inv.report().rule(&inv_id).unwrap();
    assert_eq!(inv.standing(), Standing::Broken);

    let broken_rel = Verify::new(&model)
        .given(Pipeline::at("p-1"), [GateEvent::NodeDefined, GateEvent::ValueUpdated { to: 5 }])
        .given(Mirror::at("m-1"), [MirrorEvent::Synced { to: 4 }])
        .commands([act(InitGate { id: "p-2" })])
        .depth(1)
        .walks(0, 0)
        .run()
        .expect_err("mismatched given breaks relation");
    let rel_id = RuleId::new("Gated", "MirrorMatchesPipeline");
    let rel = broken_rel.report().rule(&rel_id).unwrap();
    assert_eq!(rel.standing(), Standing::Broken);

    Verify::new(&model)
        .given(Pipeline::at("p-1"), [GateEvent::NodeDefined, GateEvent::ValueUpdated { to: 5 }])
        .given(Mirror::at("m-1"), [MirrorEvent::Synced { to: 5 }])
        .commands([act(SyncStep { pipeline: "p-1", mirror: "m-1", delta: 1 })])
        .depth(1)
        .walks(0, 0)
        .check();
}

#[test]
#[story]
fn driver_preamble_reaches_gated_invariant_and_shrinks_walks() {
    let model = InMemory::new(bank_domain::bank().unwrap());
    let failed = Verify::driver(&model)
        .provide(bank_domain::CurrentActor::Customer("sam"))
        .preamble([act(bank_domain::OpenAccount {
            account_id: "a-1",
            owner: "sam",
            tax_id: "tax-sam",
        })])
        .commands([act(bank_domain::DepositMoney { account_id: "a-1", amount: 5 })])
        .invariant("BelowTwenty", async |probe| {
            let total = probe
                .query(bank_domain::AccountTotal, bank_domain::ForAccount { account: "a-1" })
                .await?;
            if total.total >= 20 {
                return Err(Violation::new(format!("total is {:?}", total.total)));
            }
            Ok(())
        })
        .depth(1)
        .walks(10, 6)
        .run()
        .expect_err("walk of deposits reaches 20 after preamble");
    let rule = failed
        .report()
        .rules()
        .iter()
        .find(|r| r.standing() == Standing::Broken)
        .expect("broken invariant");
    let Rule::Hold { outcome: HoldOutcome::Broken { breach, .. }, .. } = rule else {
        panic!("expected broken hold");
    };
    let expected_driver_story = concat!(
        "Story::new()\n",
        "    .provide(CurrentActor::Customer(\"sam\"))\n",
        "    .when(OpenAccount { account_id: \"a-1\", owner: \"sam\", tax_id: <redacted> })\n",
        "    .replied(())\n",
        "    .when(DepositMoney { account_id: \"a-1\", amount: 5 })\n",
        "    .replied(Balance { balance: 5 })\n",
        "    .when(DepositMoney { account_id: \"a-1\", amount: 5 })\n",
        "    .replied(Balance { balance: 10 })\n",
        "    .when(DepositMoney { account_id: \"a-1\", amount: 5 })\n",
        "    .replied(Balance { balance: 15 })\n",
        "    .when(DepositMoney { account_id: \"a-1\", amount: 5 })\n",
        "    .replied(Balance { balance: 20 })\n",
        "    .holds_as_provided(\"BelowTwenty\", /* the check */)",
    );
    assert_eq!(breach.sequence().to_string(), expected_driver_story);
}
