//! `Verify` over a model defined at run time: it holds every commit to the
//! rules, which a story does not, a command that records an event its
//! aggregate does not declare is not defined, a story of what broke ends
//! with the command whose sending did, and a relation is held true of every
//! choice of its instances.

use super::prover::{Add, stub};
use crate::dynamic::{AggregateSpec, CommandSpec, Fault, ModelSpec, Related};
use crate::prelude::*;
use crate::prove::{Gap, Verdict};
use crate::snapshot::assert_snapshot;
use crate::story::DynStory;
use crate::verify::Unproved;
use crate::verify::*;
use alchemy_domain_derive::story;

#[derive(Clone, Debug, PartialEq, alchemy_domain_derive::Message)]
struct Bump(i64);

/// A counter built from specs whose invariant throws on every state, as a
/// host's callback that fails: `Bump` records itself.
fn throwing() -> InMemory {
    let counter = AggregateSpec::new("Counter", Val::new(0_i64), |_, _, _| Ok(()))
        .invariant("Throws", rule!(|_: &Val| Err(Fault::new("invariant threw"))))
        .command(CommandSpec::new(
            "Bump",
            |_| Ok("c-1".to_string()),
            |_, command, _| Ok(Exit::Success(vec![command.clone()])),
            |state, _, _| Ok(state.clone()),
        ));
    let model =
        ModelSpec::new("Throwing").aggregate(counter).build().expect("a model of specs builds");
    InMemory::new(model)
}

#[test]
#[story]
fn verify_holds_every_commit_to_the_rules_and_a_story_does_not() {
    let in_memory = throwing();
    // A story never calls the invariant on a commit (upstream's calls it
    // only for a rewrite): it runs to its end.
    DynStory::new()
        .when(Val::new(Bump(1)))
        .then(&crate::block::StreamRef::aggregate("Counter", "c-1"), [Val::new(Bump(1))])
        .outcome_on(&in_memory)
        .unwrap_or_else(|halt| panic!("{halt:?}"));
    // Verify calls it after every commit, and its fault halts the run.
    let not = Verify::new(&in_memory)
        .commands([Action { sending: Sending::named(Val::new(Bump(1))), at: None }])
        .walks(0, 0)
        .run()
        .expect_err("the invariant faults");
    assert_snapshot!("verify_holds_every_commit_to_the_rules_and_a_story_does_not", not.message);
}

#[test]
#[story]
fn a_command_that_records_an_undeclared_event_is_not_defined() {
    // `Bump` records itself, and `Counter` declares only `Added`.
    let counter = AggregateSpec::new("Counter", Val::new(0_i64), |_, _, _| Ok(()))
        .events(["Added"])
        .command(CommandSpec::new(
            "Bump",
            |_| Ok("c-1".to_string()),
            |_, command, _| Ok(Exit::Success(vec![command.clone()])),
            |state, _, _| Ok(state.clone()),
        ));
    let model =
        ModelSpec::new("Undeclared").aggregate(counter).build().expect("a model of specs builds");
    let not = Verify::new(&InMemory::new(model))
        .commands([Action { sending: Sending::named(Val::new(Bump(1))), at: None }])
        .walks(0, 0)
        .run()
        .expect_err("the command records an event its aggregate does not declare");
    assert_snapshot!("a_command_that_records_an_undeclared_event_is_not_defined", not.message);
}

#[test]
#[story]
fn a_decide_that_faults_ends_the_story_with_the_command_it_was_deciding() {
    let counter =
        AggregateSpec::new("Counter", Val::new(0_i64), |_, _, _| Ok(())).command(CommandSpec::new(
            "Bump",
            |_| Ok("c-1".to_string()),
            |_, _, _| Err(Fault::new("decide threw")),
            |state, _, _| Ok(state.clone()),
        ));
    let model =
        ModelSpec::new("Faulting").aggregate(counter).build().expect("a model of specs builds");
    let not = Verify::new(&InMemory::new(model))
        .commands([Action { sending: Sending::named(Val::new(Bump(1))), at: None }])
        .walks(0, 0)
        .run()
        .expect_err("deciding faults");
    assert_snapshot!(
        "a_decide_that_faults_ends_the_story_with_the_command_it_was_deciding",
        not.message
    );
}

/// Counters a `Bump(n)` makes, one per `n` (`c-n`), each holding `n`'s parity.
fn parities() -> AggregateSpec {
    let bump = |command: &Val| {
        (command.downcast_ref::<Bump>()).map(|Bump(n)| *n).ok_or_else(|| Fault::new("not a Bump"))
    };
    AggregateSpec::new("Counter", Val::new(0_i64), move |state, event, _| {
        *state = Val::new(bump(event)? % 2);
        Ok(())
    })
    .command(CommandSpec::new(
        "Bump",
        move |command| Ok(format!("c-{}", bump(command)?)),
        |_, command, _| Ok(Exit::Success(vec![command.clone()])),
        |state, _, _| Ok(state.clone()),
    ))
}

fn bumps(numbers: &[i64]) -> Vec<Action> {
    (numbers.iter())
        .map(|n| Action { sending: Sending::named(Val::new(Bump(*n))), at: None })
        .collect()
}

#[test]
#[story]
fn a_relation_over_one_aggregate_twice_is_given_two_instances() {
    // No two counters hold the same parity: a counter and itself would.
    let model = ModelSpec::new("Parities")
        .aggregate(parities())
        .relation_over(
            "NoTwoAlike",
            vec![("Counter".into(), None), ("Counter".into(), None)],
            rule!(|chosen: &[Related<'_>]| {
                chosen[0].state.downcast_ref::<i64>() != chosen[1].state.downcast_ref::<i64>()
            }),
        )
        .build()
        .expect("a model of specs builds");
    let in_memory = InMemory::new(model);
    let report = Verify::new(&in_memory)
        .commands(bumps(&[1, 2]))
        .walks(0, 0)
        .run()
        .expect("an odd and an even counter differ");
    assert_eq!(report.rules[0].kind, RuleKind::Relation);
    assert_eq!(report.rules[0].standing, Standing::Checked);
    let not = Verify::new(&in_memory)
        .commands(bumps(&[1, 3]))
        .walks(0, 0)
        .run()
        .expect_err("two odd counters are alike");
    assert_snapshot!("a_relation_over_one_aggregate_twice_is_given_two_instances", not.message);
    // The printed story, rewritten as a `DynStory`, runs: a story holds no model to its relations.
    let counter = |id| crate::block::StreamRef::aggregate("Counter", id);
    DynStory::new()
        .when(Val::new(Bump(1)))
        .then(&counter("c-1"), [Val::new(Bump(1))])
        .when(Val::new(Bump(3)))
        .then(&counter("c-3"), [Val::new(Bump(3))])
        .outcome_on(&in_memory)
        .unwrap_or_else(|halt| panic!("{halt:?}"));
}

#[test]
#[story]
fn a_story_verify_prints_of_a_model_defined_at_run_time_runs_as_a_dyn_story() {
    let counter =
        AggregateSpec::new("Counter", Val::new(0_i64), |_, _, _| Ok(())).command(CommandSpec::new(
            "Bump",
            |_| Ok("c-1".to_string()),
            |_, _, _| Err(Fault::new("decide threw")),
            |state, _, _| Ok(state.clone()),
        ));
    let model =
        ModelSpec::new("Faulting").aggregate(counter).build().expect("a model of specs builds");
    let in_memory = InMemory::new(model);
    let found = Verify::new(&in_memory)
        .commands([Action { sending: Sending::named(Val::new(Bump(1))), at: None }])
        .walks(0, 0)
        .run()
        .expect_err("deciding faults");
    assert_snapshot!(
        "a_story_verify_prints_of_a_model_defined_at_run_time_runs_as_a_dyn_story",
        found.to_string()
    );
    let halt = DynStory::new()
        .when(Val::new(Bump(1)))
        .outcome_on(&in_memory)
        .expect_err("the printed story, as a DynStory, faults as Verify's did");
    assert_eq!(halt.to_string(), "a host callback failed: decide threw");
}

#[test]
#[story]
fn a_command_of_a_model_defined_at_run_time_is_covered_by_no_proof() {
    let count = AggregateSpec::new("Count", Val::new(0_i64), |_, _, _| Ok(()))
        .invariant(
            "NonNegative",
            rule!(|state: &Val| Ok(state.downcast_ref::<i64>().is_some_and(|n| *n >= 0))),
        )
        .command(CommandSpec::new(
            "Add",
            |_| Ok("c".to_string()),
            |_, command, _| Ok(Exit::Success(vec![command.clone()])),
            |state, _, _| Ok(state.clone()),
        ));
    let model =
        ModelSpec::new("Counting").aggregate(count).build().expect("a model of specs builds");
    let report = Verify::new(&InMemory::new(model))
        .commands([Action { sending: Sending::named(Val::new(Add(1))), at: None }])
        .walks(0, 0)
        .proved_by(stub(Verdict::Proved))
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    assert_eq!(report.rules[0].standing, Standing::Checked);
    let gap = Gap::Command { aggregate: "Count", command: "Add".to_string() };
    assert!(
        matches!(&report.rules[0].unproved, Some(Unproved::NotCovered(found)) if *found == gap),
        "{:?}",
        report.rules[0].unproved
    );
}
