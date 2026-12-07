//! A model's relations (`ModelBuilder::relation`, upstream's
//! `Domain.Relation`): a rule about one instance of each aggregate it names,
//! held true of every choice of them, no two the same. What `Verify` finds
//! of them, as upstream's Relation.test.ts has it, is in `tests/upstream/`.

use alchemy_domain_test::model::{BlockKind, DefinitionProblem, Instance, NotInModel, OnAggregate};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::story::ScriptStep;
use alchemy_domain_test::verify::{RuleKind, Standing};

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Owned {
    pub owner: String,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Claimed {
    pub owner: String,
}

/// A name, and who claimed it.
#[derive(Debug)]
pub struct Handle;

impl Aggregate for Handle {
    const NAME: &'static str = "Handle";
    type State = Owned;
    type Event = Claimed;
    type Commands = Claim;
    fn evolve(_: Owned, event: &Claimed, _: &Envelope<'_>) -> Owned {
        Owned {
            owner: event.owner.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Claim {
    pub handle: String,
    pub owner: String,
}

impl Command for Claim {
    const NAME: &'static str = "Claim";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Claim> for Handle {
    fn target(command: &Claim) -> String {
        command.handle.clone()
    }
    fn decide(_: &Owned, command: &Claim, _: &Cx<'_>) -> Result<Vec<Claimed>, Never> {
        Ok(vec![Claimed {
            owner: command.owner.clone(),
        }])
    }
    fn reply(_: &Owned, _: &Claim) {}
}

/// Nobody holds two handles: true of two handles, and false of one handle
/// and itself, which a relation is never given.
fn one_each(handles: (Instance<'_, Handle>, Instance<'_, Handle>)) -> bool {
    let (first, second) = handles;
    first.state.owner != second.state.owner
}

fn claim(handle: &str, owner: &str) -> alchemy_domain_test::verify::Action {
    act(Claim {
        handle: handle.into(),
        owner: owner.into(),
    })
}

#[test]
fn an_aggregate_named_twice_is_two_instances_of_it() {
    let story = Story::new(
        Model::builder("Handles")
            .aggregate::<Handle>()
            .relation::<(Handle, Handle)>("NobodyHoldsTwo", one_each)
            .build()
            .expect("the handles are well defined"),
    );
    let report = Verify::new(&story)
        .commands([claim("ann", "a"), claim("bob", "b")])
        .walks(0, 0)
        .run()
        .expect("each holds one handle");
    assert_eq!(report.rules[0].kind, RuleKind::Relation);
    assert_eq!(report.rules[0].standing, Standing::Checked);
    let not = Verify::new(&story)
        .commands([claim("ann", "a"), claim("bob", "a")])
        .walks(0, 0)
        .run()
        .expect_err("a holds two handles");
    assert_eq!(
        not.report.rules[0]
            .story
            .as_ref()
            .expect("the relation is broken"),
        &[
            ScriptStep::When("Claim { handle: \"ann\", owner: \"a\" }".into()),
            ScriptStep::When("Claim { handle: \"bob\", owner: \"a\" }".into()),
        ]
    );
}

#[test]
fn a_relation_over_an_aggregate_the_model_lacks_is_refused() {
    let refused = Model::builder("Handles")
        .relation::<(Handle,)>("Owned", |(handle,)| !handle.id().is_empty())
        .build()
        .expect_err("the model has no Handle");
    assert_eq!(
        refused.problems,
        [DefinitionProblem::Unhosted {
            by: OnAggregate::Relation("Owned".into()),
            why: NotInModel::Absent {
                model: "Handles".into(),
                kind: BlockKind::Aggregate,
                name: "Handle".into(),
            },
        }]
    );
}
