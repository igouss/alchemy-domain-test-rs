//! A model's relations (`ModelBuilder::relation`, upstream's `Domain.Relation`): an aggregate
//! named twice is two instances, and one over an aggregate the model lacks is refused.

use alchemy_domain_test::model::{BlockKind, BlockRef, DefinitionProblem, NotInModel, OnAggregate};
use alchemy_domain_test::story::ScriptStep;
use alchemy_domain_test::verify::{Breach, RuleKind, Sequence, Standing};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Handles, InMemory, Message, Model, Verify, act, rule,
    story,
};
use std::convert::Infallible;

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(crate) struct Owned {
    pub owner: String,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct Claimed {
    pub owner: String,
}

/// A name, and who claimed it.
#[derive(Debug, Block)]
pub(crate) struct Handle;

impl Aggregate for Handle {
    type State = Owned;
    type Event = Claimed;
    type Commands = Claim;
    fn evolve(_: Owned, event: &Claimed, _: &Envelope<'_>) -> Owned {
        Owned { owner: event.owner.clone() }
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct Claim {
    pub handle: String,
    pub owner: String,
}

impl Handles<Claim> for Handle {
    fn target(command: &Claim) -> String {
        command.handle.clone()
    }
    fn decide(_: &Owned, command: &Claim, _: &Cx<'_>) -> Result<Vec<Claimed>, Infallible> {
        Ok(vec![Claimed { owner: command.owner.clone() }])
    }
}

#[test]
#[story]
fn an_aggregate_named_twice_is_two_instances_of_it() {
    let model = InMemory::new(
        Model::builder("Handles")
            .aggregate(Handle)
            // Nobody holds two handles: true of two handles, and false of one
            // handle and itself, which a relation is never given.
            .relation(
                "NobodyHoldsTwo",
                (Handle, Handle),
                rule!(|(first, second)| first.state.owner != second.state.owner),
            )
            .build()
            .expect("the handles are well defined"),
    );
    let report = Verify::new(&model)
        .commands([
            act(Claim { handle: "ann", owner: "a" }),
            act(Claim { handle: "bob", owner: "b" }),
        ])
        .walks(0, 0)
        .run()
        .expect("each holds one handle");
    assert_eq!(report.rules()[0].kind(), RuleKind::Relation);
    assert_eq!(report.rules()[0].standing(), Standing::Checked);
    let not = Verify::new(&model)
        .commands([
            act(Claim { handle: "ann", owner: "a" }),
            act(Claim { handle: "bob", owner: "a" }),
        ])
        .walks(0, 0)
        .run()
        .expect_err("a holds two handles");
    assert_eq!(
        not.report().rules()[0].breach().map(Breach::sequence).expect("the relation is broken"),
        &Sequence::Model {
            steps: vec![
                ScriptStep::When("Claim { handle: \"ann\", owner: \"a\" }"),
                ScriptStep::Then {
                    aggregate: "Handle",
                    target: "ann",
                    events: vec!["Claimed { owner: \"a\" }"],
                },
                ScriptStep::When("Claim { handle: \"bob\", owner: \"a\" }"),
                ScriptStep::Then {
                    aggregate: "Handle",
                    target: "bob",
                    events: vec!["Claimed { owner: \"a\" }"],
                },
                ScriptStep::HoldsRule { owner: "Handles", rule: "NobodyHoldsTwo" },
            ],
            out_of_order: false,
        }
    );
}

#[test]
#[story]
fn a_relation_over_an_aggregate_the_model_lacks_is_refused() {
    let refused = Model::builder("Handles")
        .relation("Owned", (Handle,), rule!(|(handle,)| !handle.id().is_empty()))
        .build()
        .expect_err("the model has no Handle");
    assert_eq!(
        refused.problems,
        [DefinitionProblem::Unhosted {
            by: BlockRef { kind: OnAggregate::Relation, name: "Owned" },
            why: NotInModel::Absent {
                model: "Handles",
                block: BlockRef { kind: BlockKind::Aggregate, name: "Handle" },
            },
        }]
    );
}
