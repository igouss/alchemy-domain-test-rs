//! What a model defined at run time is refused for as it is built, or as a
//! run builds its handlers: an event a consumer takes that no source emits,
//! a name two blocks share, a wait for what the model lacks, a projection a
//! rewrite reaches that does not follow it; and a rewrite whose handler dies.

use super::{counter, model, msg, of, scoring, touched};
use alchemy_domain_test::dynamic::{
    DynScenario, Fault, Halt, InputVal, ModelSpec, Name, Origin, PolicySourceSpec, PolicySpec,
    ProjectionHandler, ProjectionSourceSpec, ProjectionSpec, QuerySpec, RewriteSpec, RewrittenVal,
    Val, ViewSourceSpec, ViewSpec, Wait,
};
use alchemy_domain_test::message::{Defect, Exit};
use alchemy_domain_test::model::{Consumer, DefinitionProblem};
use alchemy_domain_test::projection::StreamWrites;
use alchemy_domain_test::story::Story;
use std::rc::Rc;

/// The problems `model` is refused for.
fn problems(model: ModelSpec) -> Vec<DefinitionProblem> {
    model.build().err().expect("not well defined").problems
}

fn counters() -> Origin {
    Origin::Aggregate(Name::from("Counter"))
}

/// A query that answers 0.
fn zero(name: &'static str) -> QuerySpec {
    QuerySpec::single(name, |_| {
        Ok(Rc::new(|_: &Val, _: &_| {
            Ok(Exit::Success(msg("Zero", "", 0)))
        }))
    })
}

#[test]
fn a_policy_that_reacts_to_an_event_no_source_emits_is_refused() {
    let echo = PolicySpec::new("Echo", |_| Ok(scoring()))
        .source(PolicySourceSpec::new(counters()).on(["Added", "Removed"]));
    let refused = problems(model().policy(echo));
    assert_eq!(
        refused,
        [DefinitionProblem::NoEmitter {
            consumer: Consumer::Policy("Echo".into()),
            sources: vec!["Counter".into()],
            event: "Removed".into(),
        }]
    );
    assert_eq!(
        refused[0].to_string(),
        "Policy Echo: none of Counter emits 'Removed'"
    );
}

#[test]
fn a_query_named_like_an_aggregate_s_command_is_refused() {
    assert_eq!(
        problems(model().query(zero("Add"))),
        [DefinitionProblem::DuplicateName { name: "Add".into() }]
    );
}

#[test]
fn a_query_waits_only_for_what_the_model_holds() {
    let seen = || zero("Seen").waits_for(Wait::View("Totals".into()));
    model()
        .query(seen())
        .build()
        .expect("Totals is the model's");
    assert_eq!(
        problems(model().query(seen().waits_for(Wait::Projection("Ledger".into())))),
        [DefinitionProblem::UnknownWait {
            query: "Seen".into(),
            read: "Ledger".into(),
        }]
    );
}

/// A projection that takes what it is given and follows no rewrite.
struct Unfollowing;

impl ProjectionHandler for Unfollowing {
    fn project(
        &self,
        _: usize,
        _: &InputVal<'_>,
        _: &mut StreamWrites,
    ) -> Result<Result<(), Defect>, Fault> {
        Ok(Ok(()))
    }
    fn follows(&self, _: usize) -> bool {
        false
    }
    fn rewrite(
        &self,
        _: usize,
        _: &RewrittenVal<'_>,
        _: &mut StreamWrites,
    ) -> Result<Result<(), Defect>, Fault> {
        Err(Fault::new("Unfollowing follows no rewrite"))
    }
}

/// The counter, a projection of its `Added` events that follows no rewrite,
/// and a rewrite that changes `changes`.
fn reaching(changes: &'static str) -> Story {
    let model = model()
        .projection(
            ProjectionSpec::new("Adds", |_| Ok(Rc::new(Unfollowing)))
                .source(ProjectionSourceSpec::new(counters()).on(["Added"])),
        )
        .rewrite(
            RewriteSpec::new("Double", "Counter")
                .changes([changes])
                .event(|_: &Val, event: &Val, _: &_| {
                    let tag = if event.tag() == "Added" {
                        "Added"
                    } else {
                        "Noted"
                    };
                    Ok(Ok(Some(msg(tag, "c-1", of(event).n * 2))))
                }),
        );
    Story::new(model.build().expect("the model is well defined"))
}

#[test]
fn a_rewrite_reaches_a_projection_by_the_tags_it_changes_and_the_projection_takes() {
    let doubled = || {
        DynScenario::new()
            .given(&counter(), [msg("Added", "c-1", 1), msg("Noted", "c-1", 2)])
            .rewrite(&counter(), "Double", msg("Double", "", 0))
    };
    // It changes only `Noted`, which `Adds` does not take.
    doubled()
        .outcome(&reaching("Noted"))
        .unwrap_or_else(|halt| panic!("{halt:?}"));
    // It changes `Added`, which `Adds` takes: the run's handlers refuse the model.
    let Err(Halt::Refused(refused)) = doubled().outcome(&reaching("Added")) else {
        panic!("Adds does not follow Double");
    };
    assert_eq!(
        refused.problems,
        [DefinitionProblem::MissingRewriteHandler {
            projection: "Adds".into(),
            rewrite: "Double".into(),
        }]
    );
}

#[test]
fn a_rewrite_with_no_event_handler_reaches_nothing() {
    let model = model()
        .projection(
            ProjectionSpec::new("Adds", |_| Ok(Rc::new(Unfollowing)))
                .source(ProjectionSourceSpec::new(counters()).on(["Added"])),
        )
        .rewrite(RewriteSpec::new("Nothing", "Counter"));
    DynScenario::new()
        .given(&counter(), [msg("Added", "c-1", 1)])
        .rewrite(&counter(), "Nothing", msg("Nothing", "", 0))
        .outcome(&Story::new(
            model.build().expect("the model is well defined"),
        ))
        .unwrap_or_else(|halt| panic!("{halt:?}"));
}

#[test]
fn a_rewrite_reaches_a_projection_through_a_view_that_passes_on_what_it_takes() {
    let passing = ViewSpec::new("Passing").source(ViewSourceSpec::new(counters()).on(["Added"]));
    let model = model()
        .view(passing)
        .projection(
            ProjectionSpec::new("Passed", |_| Ok(Rc::new(Unfollowing)))
                .source(ProjectionSourceSpec::new(Origin::View("Passing".into())).on(["Added"])),
        )
        .rewrite(
            RewriteSpec::new("Double", "Counter")
                .changes(["Added"])
                .event(|_: &Val, event: &Val, _: &_| Ok(Ok(Some(event.clone())))),
        );
    let Err(Halt::Refused(refused)) = DynScenario::new()
        .given(&counter(), [msg("Added", "c-1", 1)])
        .outcome(&Story::new(
            model.build().expect("the model is well defined"),
        ))
    else {
        panic!("Passed does not follow Double");
    };
    assert_eq!(
        refused.problems,
        [DefinitionProblem::MissingRewriteHandler {
            projection: "Passed".into(),
            rewrite: "Double".into(),
        }]
    );
}

#[test]
fn a_rewrite_whose_handler_dies_changes_nothing() {
    let model = model().rewrite(
        RewriteSpec::new("Blank", "Counter")
            .event(|_: &Val, _: &Val, _: &_| Ok(Err(Defect::new("Blank returned nothing")))),
    );
    let failed = DynScenario::new()
        .given(&counter(), [msg("Added", "c-1", 1)])
        .rewrite(&counter(), "Blank", msg("Blank", "", 0))
        .outcome(&Story::new(
            model.build().expect("the model is well defined"),
        ))
        .expect_err("the rewrite dies");
    let Halt::Failed(failed) = failed else {
        panic!("the story fails: {failed:?}");
    };
    assert_eq!(failed.reason(), "Rewrite: Blank returned nothing");
    assert_eq!(touched(&failed), [("Counter/c-1", vec!["Added"])]);
}
