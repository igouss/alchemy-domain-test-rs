//! Mirrors `test/Assure.test.ts` where it is about what `Verify` finds: what a model says can
//! happen must be reached. (Its lock cases are mirrored in `tests/lock/`.)

use super::{Chore, ChoreState, Drop, Nudge, standings};
use alchemy_domain_test::verify::{RuleId, RuleKind, Standing};
use alchemy_domain_test::{InMemory, Model, Verify, act, rule};

/// Mirrors "a model that keeps its rules by doing nothing fails on what it says can happen": the
/// shop is shut, so no command it is sent records anything. Its invariant holds, and its
/// `sometimes` is never reached, which alone fails the check.
#[test]
fn a_model_that_keeps_its_rules_by_doing_nothing_fails_on_what_it_says_can_happen() {
    let shut = Model::builder("Shut")
        .aggregate(Chore)
        .invariant("NothingIsLost", rule!(|world| world.instances(Chore).count() <= 1))
        .sometimes(
            "SomethingIsDone",
            rule!(|world| {
                world.instances(Chore).any(|(_, chore)| *chore == ChoreState::Dropped)
            }),
        )
        .build()
        .expect("the shut model is well defined");
    let not = Verify::new(&InMemory::new(shut))
        .commands([act(Nudge { id: "c-1".into() }), act(Drop { id: "c-1".into() })])
        .depth(2)
        .walks(20, 1)
        .run()
        .expect_err("nothing is ever done");
    assert_eq!(
        standings(not.report()),
        [
            (RuleId::new("Shut", "NothingIsLost"), RuleKind::ModelInvariant, Standing::Checked),
            (RuleId::new("Shut", "SomethingIsDone"), RuleKind::Sometimes, Standing::Unreached),
        ]
    );
    assert!(
        not.message().contains(
            "Shut.SomethingIsDone (sometimes) is never reached: no sequence run gets there"
        ),
        "{}",
        not.message()
    );
}
