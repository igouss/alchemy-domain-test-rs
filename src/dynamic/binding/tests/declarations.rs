//! What a model defined at run time declares (view sources, recorded and emitted events, rules):
//! an event a block does not declare fails what recorded it, and commits nothing.

use super::{counter, msg, named_context, of, recording, shouting, touched};
use crate::Defect;
use crate::Effects;
use crate::InMemory;
use crate::block::{Name, Origin, StreamRef};
use crate::dynamic::{
    AggregateSpec, BatchVal, CompactionHandler, CompactionSpec, DecisionSpec, Fault, Halt,
    ModelSpec, OperationRef, PolicyHandler, PolicySourceSpec, PolicySpec, RewriteSpec, SagaHandler,
    SagaSpec, StepVal, Tags, Val, ViewSourceSpec, ViewSpec,
};
use crate::model::{BlockRef, Consumer, DefinitionProblem};
use crate::rewrite::RewriteOptions;
use crate::rule;
use crate::story;
use crate::story::{DynStory, Sent};
use std::rc::Rc;

#[test]
#[story]
fn a_view_spec_folds_each_source_once() {
    let counter_source = || ViewSourceSpec::new(Origin::Aggregate(Name::from("Counter")));
    let error = ModelSpec::new("Echoing")
        .aggregate(AggregateSpec::new(
            "Counter",
            msg("Count", "", 0),
            |_: &mut Val, _: &Val, _: &_| Ok(()),
        ))
        .view(ViewSpec::new("Echoes").source(counter_source()).source(counter_source()))
        .build()
        .expect_err("not well defined");
    assert_eq!(
        error.problems,
        [DefinitionProblem::SourceTwice {
            consumer: BlockRef { kind: Consumer::View, name: "Echoes" },
            origin: Origin::Aggregate("Counter"),
        }]
    );
}

/// `Counter`, whose `Add` declares the request context `Operator`, and a
/// saga `Adder` whose run sends `Add`.
#[story]
fn operated() -> InMemory {
    let add = recording("Add", "Added").context([named_context("Operator")]);
    let counter =
        AggregateSpec::new("Counter", msg("Count", "", 0), |_: &mut Val, _: &Val, _: &_| Ok(()))
            .command(add);
    let adder: SagaHandler = Rc::new(|cx: Effects, _: String, _: Val| {
        Box::pin(async move {
            drop(cx.send_val(msg("Add", "c-1", 1)).await);
            Ok(msg("Done", "", 0))
        })
    });
    let model = ModelSpec::new("Counting").aggregate(counter);
    InMemory::new(model.saga(SagaSpec::new("Adder", move |_| Ok(adder.clone()))).build().unwrap())
}

/// A command of a model defined at run time declares a request context by
/// its name: sent without it, it dies naming it; provided, it is decided.
#[test]
#[story]
fn a_command_that_declares_a_named_context_dies_sent_without_it() {
    let failed = DynStory::new()
        .when(msg("Add", "c-1", 1))
        .outcome_on(&operated())
        .expect_err("no operator is provided");
    let Halt::Failed(failed) = failed else { panic!("{failed}") };
    assert_eq!(
        failed.reason(),
        "When: Add needs the request context Operator, and was sent without it"
    );
    DynStory::new()
        .provide("Operator", "sam")
        .when(msg("Add", "c-1", 1))
        .then(&counter(), [msg("Added", "c-1", 1)])
        .outcome_on(&operated())
        .expect("provided, it is decided");
}

/// A saga run a dynamic story starts is given nothing the story provides: `Adder`'s `Add` dies
/// without the operator the story provided.
#[test]
#[story]
fn a_saga_run_is_given_nothing_a_dynamic_story_provides() {
    let failed = DynStory::new()
        .provide("Operator", "sam")
        .start("Adder", "a-1", msg("Start", "", 0))
        .outcome_on(&operated())
        .expect_err("Add is sent without an operator");
    let Halt::Failed(failed) = failed else { panic!("{failed}") };
    assert_eq!(
        failed.reason(),
        "saga Adder run a-1 died with Add needs the request context Operator, and was sent without it, which no step asserts"
    );
}

/// `Counter`, whose `Add` declares the request contexts `Operator` and `Desk`.
fn staffed() -> InMemory {
    let add = recording("Add", "Added").context([named_context("Operator"), named_context("Desk")]);
    let counter =
        AggregateSpec::new("Counter", msg("Count", "", 0), |_: &mut Val, _: &Val, _: &_| Ok(()))
            .command(add);
    InMemory::new(ModelSpec::new("Staffed").aggregate(counter).build().unwrap())
}

/// A dynamic story provides its named services in the order of its steps: one given by name
/// keeps what an earlier step computes under another name and replaces what one computes under
/// its own, and one computed replaces what was given under its name.
#[test]
fn named_services_are_provided_in_the_order_of_the_steps() {
    let unstaffed = |_: &Sent<'_>| Err::<&str, _>("no one is at the desk");
    DynStory::new()
        .provide_with("Operator", |_: &Sent<'_>| Ok::<_, &str>("sam"))
        .provide("Desk", "front")
        .when(msg("Add", "c-1", 1))
        .then(&counter(), [msg("Added", "c-1", 1)])
        .provide_with("Desk", unstaffed)
        .provide("Desk", "back")
        .when(msg("Add", "c-1", 2))
        .then(&counter(), [msg("Added", "c-1", 2)])
        .outcome_on(&staffed())
        .expect("each when is sent with an operator and a desk");
    let failed = DynStory::new()
        .provide("Desk", "front")
        .provide_with("Desk", unstaffed)
        .provide("Operator", "sam")
        .when(msg("Add", "c-1", 1))
        .outcome_on(&staffed())
        .expect_err("the desk is computed, and computing it fails");
    let Halt::Failed(failed) = failed else { panic!("{failed}") };
    assert_eq!(failed.reason(), "When: Desk could not be provided: no one is at the desk");
}

/// `Counter` declaring only `Added`: `Add` records it, `Shout` records `Loud`.
fn declaring() -> AggregateSpec {
    AggregateSpec::new("Counter", msg("Count", "", 0), |_: &mut Val, _: &Val, _: &_| Ok(()))
        .events(["Added"])
        .command(recording("Add", "Added"))
        .command(recording("Shout", "Loud"))
}

/// A rewrite of `Counter` that turns each event into a `Loud`.
fn louder() -> RewriteSpec {
    RewriteSpec::new("Louder", "Counter").event(Tags::Any, |_: &Val, event: &Val, _: &_| {
        Ok(Ok(Some(msg("Loud", "c-1", of(event).n))))
    })
}

/// Rolls an instance up into one `Loud`, which `Counter` does not declare.
struct LoudRollup;

impl CompactionHandler for LoudRollup {
    fn rollup(&self, _: &Val, id: &str, version: u64) -> Result<Vec<Val>, Fault> {
        if (id, version) != ("c-1", 1) {
            return Err(Fault::new(format!("rolled up {id} at version {version}, not c-1 at 1")));
        }
        Ok(vec![msg("Loud", "c-1", 1)])
    }
    fn archive(&self, _: &BatchVal<'_>) -> Result<(), Defect> {
        Err(Defect::new("a roll-up of undeclared events archives nothing"))
    }
}

/// A saga `Shouter` whose run sends `Shout`.
fn shouter(model: ModelSpec) -> ModelSpec {
    let saga: SagaHandler = Rc::new(|cx: Effects, _: String, _: Val| {
        Box::pin(async move {
            drop(cx.send_val(msg("Shout", "c-1", 1)).await);
            Ok(msg("Done", "", 0))
        })
    });
    model.saga(SagaSpec::new("Shouter", move |_| Ok(saga.clone())))
}

/// A policy `Rewriting` that runs `louder` on `Counter/c-1` after each event.
fn rewriting(model: ModelSpec) -> ModelSpec {
    let rewriting: PolicyHandler = Rc::new(|_, cx: Effects, _| {
        Box::pin(async move {
            let louder = Name::from("Louder");
            let input = msg("Input", "", 0);
            drop(cx.rewrite_on(&counter(), &louder, &input, RewriteOptions::default()).await);
        })
    });
    model.rewrite(louder()).policy(
        PolicySpec::new("Rewriting", move |_| Ok(rewriting.clone()))
            .source(PolicySourceSpec::new(Origin::Aggregate(Name::from("Counter")))),
    )
}

/// An aggregate `Tally` declaring `Counted`, and a decision `Both` that
/// reads `Counter` then `Tally` and records one event on each: the first
/// declared, the second not.
#[story]
fn tallying(model: ModelSpec) -> ModelSpec {
    let tally =
        AggregateSpec::new("Tally", msg("Count", "", 0), |_: &mut Val, _: &Val, _: &_| Ok(()))
            .events(["Counted"]);
    let both = DecisionSpec::new(
        "Both",
        |_: &Val| Ok(vec![(Name::from("Counter"), "c-1"), (Name::from("Tally"), "t-1")]),
        |recording, _: &Val, _: &_| {
            recording.record(0, msg("Added", "c-1", 1))?;
            recording.record(1, msg("Loud", "t-1", 1))?;
            Ok(Ok(()))
        },
        |_: &[_], _: &[Val], _: &Val| Ok(msg("Done", "", 0)),
    )
    .reads_aggregate("Counter")
    .reads_aggregate("Tally");
    model.aggregate(tally).decision(both)
}

/// A compaction `Squash` that rolls `Counter` up with `LoudRollup`.
fn squashing(model: ModelSpec) -> ModelSpec {
    model.compaction(CompactionSpec::new("Squash", "Counter", |_| Ok(Rc::new(LoudRollup))))
}

/// A view `Undeclared` that declares only `Quiet`, and emits `Loud` for every event.
fn undeclared_view(model: ModelSpec) -> ModelSpec {
    model.view(
        ViewSpec::new("Undeclared").events(["Quiet"]).source(
            ViewSourceSpec::new(Origin::Aggregate(Name::from("Counter")))
                .emit(|_, _: &Val, _: &Val| Ok(vec![msg("Loud", "", 0)])),
        ),
    )
}

/// What records an undeclared event, the model it records it in (`more`
/// of `declaring`), what runs on it, the reason it fails with, and the
/// events each stream it touched holds after.
type Row = (
    &'static str,
    fn(ModelSpec) -> ModelSpec,
    DynStory,
    String,
    Vec<(StreamRef, Vec<&'static str>)>,
);

#[test]
fn an_undeclared_event_fails_what_recorded_it_and_commits_nothing() {
    let loud = "DefinitionError: Counter does not declare event 'Loud'";
    let added =
        || DynStory::new().when(msg("Add", "c-1", 1)).then(&counter(), [msg("Added", "c-1", 1)]);
    let given = || DynStory::new().given(&counter(), [msg("Added", "c-1", 1)]);
    let died = |policy| {
        format!(
            "a policy or projection failed: policy {policy} ← Added (Counter/c-1#1) died: {loud}"
        )
    };
    let rows: Vec<Row> = vec![
        (
            "a command",
            |model| model,
            DynStory::new().when(msg("Shout", "c-1", 1)),
            format!("When: {loud}"),
            vec![(StreamRef::aggregate("Counter", "c-1"), vec![])],
        ),
        (
            "history",
            |model| model,
            DynStory::new().given(&counter(), [msg("Added", "c-1", 1), msg("Loud", "c-1", 2)]),
            format!("Given: {loud}"),
            vec![(StreamRef::aggregate("Counter", "c-1"), vec![])],
        ),
        (
            "a policy's command",
            shouting,
            added(),
            died("Shouting"),
            vec![(StreamRef::aggregate("Counter", "c-1"), vec!["Added"])],
        ),
        (
            "a saga's command",
            shouter,
            DynStory::new().start("Shouter", "s-1", msg("Start", "", 0)),
            format!("saga Shouter run s-1 died with {loud}, which no step asserts"),
            vec![],
        ),
        (
            "a decision",
            tallying,
            DynStory::new().when(msg("Both", "", 0)),
            "When: DefinitionError: Tally does not declare event 'Loud'".to_string(),
            vec![(StreamRef::aggregate("Counter", "c-1"), vec![]), (StreamRef::aggregate("Tally", "t-1"), vec![])],
        ),
        (
            "a rewrite",
            |model| model.rewrite(louder()),
            given().rewrite(&counter(), "Louder", msg("Input", "", 0)),
            format!("Rewrite: {loud}"),
            vec![(StreamRef::aggregate("Counter", "c-1"), vec!["Added"])],
        ),
        (
            "a policy's rewrite",
            rewriting,
            added(),
            died("Rewriting"),
            vec![(StreamRef::aggregate("Counter", "c-1"), vec!["Added"])],
        ),
        (
            "a roll-up",
            squashing,
            given().compact(&counter(), "Squash"),
            format!("Compact: {loud}"),
            vec![(StreamRef::aggregate("Counter", "c-1"), vec!["Added"])],
        ),
        (
            "a view's emission",
            undeclared_view,
            given(),
            "a policy or projection failed: DefinitionError: Undeclared emitted 'Loud', which it does not declare in events".to_string(),
            vec![(StreamRef::aggregate("Counter", "c-1"), vec!["Added"])],
        ),
    ];
    for (records, more, scenario, reason, streams) in rows {
        let model = more(ModelSpec::new("Loud").aggregate(declaring()))
            .build()
            .expect("the model is well defined");
        let failed = match scenario.outcome_on(&InMemory::new(model)) {
            Err(Halt::Failed(failure)) => failure,
            other => panic!("{records}: expected the story to fail, got {other:?}"),
        };
        assert_eq!(failed.reason(), reason, "{records}");
        assert_eq!(touched(&failed), streams, "{records}");
    }
}

#[test]
fn a_story_never_calls_an_aggregates_rules_on_a_commit() {
    // Upstream's Story calls an invariant only for a rewrite: one that throws
    // on every state halts nothing here. `Verify` of the same model halts
    // on it (src/verify/tests/dynamic.rs).
    let model = ModelSpec::new("Ruled")
        .aggregate(
            declaring()
                .invariant("Throws", rule!(|_: &Val| Err(Fault::new("invariant threw"))))
                .transition(
                    "Throws too",
                    rule!(|_: &StepVal<'_, Val>| { Err(Fault::new("transition threw")) }),
                ),
        )
        .build()
        .expect("the model is well defined");
    DynStory::new()
        .when(msg("Add", "c-1", 1))
        .then(&counter(), [msg("Added", "c-1", 1)])
        .outcome_on(&InMemory::new(model))
        .unwrap_or_else(|halt| panic!("{halt:?}"));
}

#[test]
fn an_operation_is_its_system_and_name_not_its_full_name() {
    let (left, right) = (OperationRef::new("A.b", "c"), OperationRef::new("A", "b.c"));
    assert_eq!(left.full_name(), right.full_name());
    assert_ne!(left.key, right.key);
    assert_eq!(OperationRef::new("A", "b.c").key, right.key);
}
