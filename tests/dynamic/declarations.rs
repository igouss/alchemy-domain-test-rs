//! What a model defined at run time declares: a view's sources, the events
//! its aggregates record and its views emit, and its rules. An event a block
//! does not declare fails what recorded it, and commits nothing.

use super::{counter, msg, of, recording, touched};
use alchemy_domain_test::dynamic::{
    AggregateSpec, BatchVal, CompactionHandler, CompactionSpec, DecisionSpec, DynEffects,
    DynScenario, Fault, Halt, ModelSpec, Name, Origin, PolicyHandler, PolicySourceSpec, PolicySpec,
    RewriteSpec, SagaHandler, SagaSpec, Val, ViewSourceSpec, ViewSpec,
};
use alchemy_domain_test::message::Defect;
use alchemy_domain_test::model::{Consumer, DefinitionProblem};
use alchemy_domain_test::rewrite::RewriteOptions;
use alchemy_domain_test::story::{Story, StoryFailure};
use std::rc::Rc;

#[test]
fn a_view_spec_folds_each_source_once() {
    let counter_source = || ViewSourceSpec::new(Origin::Aggregate(Name::from("Counter")));
    let error = ModelSpec::new("Echoing")
        .aggregate(AggregateSpec::new(
            "Counter",
            msg("Count", "", 0),
            |_: &mut Val, _: &Val, _: &_| Ok(()),
        ))
        .view(
            ViewSpec::new("Echoes")
                .source(counter_source())
                .source(counter_source()),
        )
        .build()
        .err()
        .expect("not well defined");
    assert_eq!(
        error.problems,
        [DefinitionProblem::SourceTwice {
            consumer: Consumer::View("Echoes".into()),
            origin: Origin::Aggregate("Counter".into()),
        }]
    );
}

#[test]
fn an_undeclared_emission_is_a_definition_error() {
    // The view declares only `Quiet`, and emits `Loud` for every event.
    let model = ModelSpec::new("Noisy")
        .aggregate(
            AggregateSpec::new(
                "Counter",
                msg("Count", "", 0),
                |_: &mut Val, _: &Val, _: &_| Ok(()),
            )
            .command(recording("Add", "Added")),
        )
        .view(
            ViewSpec::new("Undeclared").events(["Quiet"]).source(
                ViewSourceSpec::new(Origin::Aggregate(Name::from("Counter")))
                    .emit(|_, _: &Val, _: &Val| Ok(vec![msg("Loud", "", 0)])),
            ),
        )
        .build()
        .expect("the model is well defined");
    let outcome = DynScenario::new()
        .given(&counter(), [msg("Added", "c-1", 5)])
        .outcome(&Story::new(model));
    let Err(Halt::Failed(failed)) = outcome else {
        panic!("expected the story to fail, got {outcome:?}");
    };
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: DefinitionError: Undeclared emitted 'Loud', which it does not declare in events"
    );
}

/// `Counter` declaring only `Added`: `Add` records it, `Shout` records `Loud`.
fn declaring() -> AggregateSpec {
    AggregateSpec::new(
        "Counter",
        msg("Count", "", 0),
        |_: &mut Val, _: &Val, _: &_| Ok(()),
    )
    .events(["Added"])
    .command(recording("Add", "Added"))
    .command(recording("Shout", "Loud"))
}

/// A story of a model of `declaring` and `more`, that fails.
fn failure_of(more: impl FnOnce(ModelSpec) -> ModelSpec, scenario: DynScenario) -> StoryFailure {
    let model = more(ModelSpec::new("Loud").aggregate(declaring()))
        .build()
        .expect("the model is well defined");
    match scenario.outcome(&Story::new(model)) {
        Err(Halt::Failed(failure)) => failure,
        other => panic!("expected the story to fail, got {other:?}"),
    }
}

#[test]
fn a_command_that_records_an_event_its_aggregate_does_not_declare_fails_its_step() {
    let failed = failure_of(
        |model| model,
        DynScenario::new().when(msg("Shout", "c-1", 1)),
    );
    assert_eq!(
        failed.reason(),
        "When: DefinitionError: Counter does not declare event 'Loud'"
    );
    assert_eq!(touched(&failed), [("Counter/c-1", vec![])]);
}

#[test]
fn history_the_aggregate_does_not_declare_fails_the_given() {
    let failed = failure_of(
        |model| model,
        DynScenario::new().given(&counter(), [msg("Added", "c-1", 1), msg("Loud", "c-1", 2)]),
    );
    assert_eq!(
        failed.reason(),
        "Given: DefinitionError: Counter does not declare event 'Loud'"
    );
    assert_eq!(touched(&failed), [("Counter/c-1", vec![])]);
}

#[test]
fn a_policy_whose_command_records_an_undeclared_event_dies() {
    let shouting: PolicyHandler = Rc::new(|_, cx: alchemy_domain_test::effects::Effects, _| {
        Box::pin(async move {
            drop(cx.send_val(msg("Shout", "c-1", 1)).await);
        })
    });
    let failed = failure_of(
        |model| {
            model.policy(
                PolicySpec::new("Shouting", move |_| Ok(shouting.clone())).source(
                    PolicySourceSpec::new(Origin::Aggregate(Name::from("Counter")))
                        .reacts(|event: &Val| Ok(event.tag() == "Added")),
                ),
            )
        },
        DynScenario::new()
            .when(msg("Add", "c-1", 1))
            .then(&counter(), [msg("Added", "c-1", 1)]),
    );
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy Shouting ← Added (Counter/c-1#1) died: DefinitionError: Counter does not declare event 'Loud'"
    );
    assert_eq!(touched(&failed), [("Counter/c-1", vec!["Added"])]);
}

#[test]
fn a_saga_whose_command_records_an_undeclared_event_dies() {
    let shouting: SagaHandler = Rc::new(
        |cx: alchemy_domain_test::effects::Effects, _: String, _: Val| {
            Box::pin(async move {
                drop(cx.send_val(msg("Shout", "c-1", 1)).await);
                Ok(msg("Done", "", 0))
            })
        },
    );
    let failed = failure_of(
        |model| model.saga(SagaSpec::new("Shouter", move |_| Ok(shouting.clone()))),
        DynScenario::new().start("Shouter", "s-1", msg("Start", "", 0)),
    );
    assert_eq!(
        failed.reason(),
        "saga Shouter run s-1 died with DefinitionError: Counter does not declare event 'Loud', which no step asserts"
    );
}

#[test]
fn a_decision_commits_every_event_or_none() {
    // It reads `Counter` then `Tally`, and records one event on each: the
    // first is declared, the second is not, so neither commits.
    let tally = AggregateSpec::new(
        "Tally",
        msg("Count", "", 0),
        |_: &mut Val, _: &Val, _: &_| Ok(()),
    )
    .events(["Counted"]);
    let both = DecisionSpec::new(
        "Both",
        "Both",
        |_: &Val| {
            Ok(vec![
                (Name::from("Counter"), "c-1".to_string()),
                (Name::from("Tally"), "t-1".to_string()),
            ])
        },
        |recording, _: &Val, _: &_| {
            recording.record(0, msg("Added", "c-1", 1))?;
            recording.record(1, msg("Loud", "t-1", 1))?;
            Ok(Ok(()))
        },
        |_: &[_], _: &[Val], _: &Val| Ok(msg("Done", "", 0)),
    )
    .reads_aggregate("Counter")
    .reads_aggregate("Tally");
    let failed = failure_of(
        |model| model.aggregate(tally).decision(both),
        DynScenario::new().when(msg("Both", "", 0)),
    );
    assert_eq!(
        failed.reason(),
        "When: DefinitionError: Tally does not declare event 'Loud'"
    );
    assert_eq!(
        touched(&failed),
        [("Counter/c-1", vec![]), ("Tally/t-1", vec![])]
    );
}

#[test]
fn a_rewrite_that_stores_an_undeclared_event_changes_nothing() {
    let failed =
        failure_of(
            |model| {
                model.rewrite(RewriteSpec::new("Louder", "Counter").event(
                    |_: &Val, event: &Val, _: &_| Ok(Ok(Some(msg("Loud", "c-1", of(event).n)))),
                ))
            },
            DynScenario::new()
                .given(&counter(), [msg("Added", "c-1", 1)])
                .rewrite(&counter(), "Louder", msg("Input", "", 0)),
        );
    assert_eq!(
        failed.reason(),
        "Rewrite: DefinitionError: Counter does not declare event 'Loud'"
    );
    assert_eq!(touched(&failed), [("Counter/c-1", vec!["Added"])]);
}

#[test]
fn a_policy_whose_rewrite_stores_an_undeclared_event_dies() {
    let rewriting: PolicyHandler = Rc::new(|_, cx: alchemy_domain_test::effects::Effects, _| {
        Box::pin(async move {
            let rewritten = cx
                .rewrite_on(
                    &counter(),
                    &Name::from("Louder"),
                    msg("Input", "", 0),
                    RewriteOptions::default(),
                )
                .await;
            drop(rewritten);
        })
    });
    let failed = failure_of(
        |model| {
            model
                .rewrite(RewriteSpec::new("Louder", "Counter").event(
                    |_: &Val, event: &Val, _: &_| Ok(Ok(Some(msg("Loud", "c-1", of(event).n)))),
                ))
                .policy(
                    PolicySpec::new("Rewriting", move |_| Ok(rewriting.clone())).source(
                        PolicySourceSpec::new(Origin::Aggregate(Name::from("Counter"))),
                    ),
                )
        },
        DynScenario::new()
            .when(msg("Add", "c-1", 1))
            .then(&counter(), [msg("Added", "c-1", 1)]),
    );
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy Rewriting ← Added (Counter/c-1#1) died: DefinitionError: Counter does not declare event 'Loud'"
    );
}

/// Rolls an instance up into one `Loud`, which `Counter` does not declare.
struct LoudRollup;

impl CompactionHandler for LoudRollup {
    fn rollup(&self, _: &Val, id: &str, version: u64) -> Result<Vec<Val>, Fault> {
        assert_eq!((id, version), ("c-1", 1));
        Ok(vec![msg("Loud", "c-1", 1)])
    }
    fn archive(&self, _: &BatchVal<'_>) -> Result<(), Defect> {
        panic!("a roll-up of undeclared events archives nothing")
    }
}

#[test]
fn a_roll_up_of_undeclared_events_compacts_nothing() {
    let failed = failure_of(
        |model| {
            model.compaction(CompactionSpec::new("Squash", "Counter", |_| {
                Ok(Rc::new(LoudRollup))
            }))
        },
        DynScenario::new()
            .given(&counter(), [msg("Added", "c-1", 1)])
            .compact(&counter(), "Squash"),
    );
    assert_eq!(
        failed.reason(),
        "Compact: DefinitionError: Counter does not declare event 'Loud'"
    );
    assert_eq!(touched(&failed), [("Counter/c-1", vec!["Added"])]);
}

#[test]
fn a_story_never_calls_an_aggregates_rules_on_a_commit() {
    // Upstream's Story calls an invariant only for a rewrite: one that throws
    // on every state halts nothing here. `Verify` of the same model halts
    // on it (src/verify/tests/dynamic.rs).
    let model = ModelSpec::new("Ruled")
        .aggregate(
            declaring()
                .invariant("Throws", |_: &Val| Err(Fault::new("invariant threw")))
                .transition("Throws too", |_: &Val, _: &Val| {
                    Err(Fault::new("transition threw"))
                }),
        )
        .build()
        .expect("the model is well defined");
    DynScenario::new()
        .when(msg("Add", "c-1", 1))
        .then(&counter(), [msg("Added", "c-1", 1)])
        .outcome(&Story::new(model))
        .unwrap_or_else(|halt| panic!("{halt:?}"));
}
