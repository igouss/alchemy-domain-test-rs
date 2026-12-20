//! What a model defined at run time is refused for as it is built or run, and which projections
//! a rewrite reaches; a rewrite whose handler dies changes nothing.

use super::{counter, model, msg, of, reader, scoring, touched};
use crate::InMemory;
use crate::block::{Name, Origin, StreamRef};
use crate::dynamic::{
    Halt, Handed, Handled, InputVal, Key, ModelSpec, PolicySourceSpec, PolicySpec,
    ProjectionHandler, ProjectionSourceSpec, ProjectionSpec, QuerySpec, ReadGuard, RewriteSpec,
    RewrittenVal, StreamSpec, Tags, Val, ViewSourceSpec, ViewSpec, Wait,
};
use crate::model::{BlockKind, BlockRef, Consumer, DefinitionProblem};
use crate::story;
use crate::story::DynStory;
use crate::story::step::Check;
use crate::{Defect, Exit};
use std::rc::Rc;

fn problems(model: ModelSpec) -> Vec<DefinitionProblem> {
    model.build().expect_err("not well defined").problems
}

fn counters() -> Origin {
    Origin::Aggregate(Name::from("Counter"))
}

fn zero(name: &'static str) -> QuerySpec {
    QuerySpec::single(name, |_| Ok(Rc::new(|_: &Val, _: &_| Ok(Exit::Success(msg("Zero", "", 0))))))
}

#[test]
#[story]
fn a_policy_that_reacts_to_an_event_no_source_emits_is_refused() {
    let echo = PolicySpec::new("Echo", |_| Ok(scoring()))
        .source(PolicySourceSpec::new(counters()).on(["Added", "Removed"]));
    let refused = problems(model().policy(echo));
    assert_eq!(
        refused,
        [DefinitionProblem::NoEmitter {
            consumer: BlockRef { kind: Consumer::Policy, name: "Echo" },
            sources: vec!["Counter"],
            event: "Removed",
        }]
    );
    assert_eq!(refused[0].to_string(), "Policy Echo: none of Counter emits 'Removed'");
}

#[test]
#[story]
fn a_query_named_like_an_aggregate_s_command_is_refused() {
    assert_eq!(
        problems(model().query(zero("Add"))),
        [DefinitionProblem::DuplicateName { name: "Add" }]
    );
}

#[test]
#[story]
fn a_query_waits_only_for_what_the_model_holds() {
    let seen = || zero("Seen").waits_for(Wait::view(Key::named("Totals")));
    model().query(seen()).build().expect("Totals is the model's");
    assert_eq!(
        problems(model().query(seen().waits_for(Wait::projection(Key::named("Ledger"))))),
        [DefinitionProblem::UnknownWait {
            query: "Seen",
            read: BlockRef { kind: BlockKind::Projection, name: "Ledger" }
        }]
    );
}

/// A projection that takes what it is given and follows no rewrite.
struct Unfollowing;

impl ProjectionHandler for Unfollowing {
    fn batch(&self) -> usize {
        1
    }
    fn follows(&self, _: usize) -> bool {
        false
    }
    fn project(&mut self, _: &mut [Handed<InputVal<'_>>]) -> Handled {
        Ok(Ok(()))
    }
    fn rewrite(&mut self, _: &mut [Handed<RewrittenVal<'_>>]) -> Handled {
        Ok(Ok(()))
    }
}

/// The counter, a projection of its `Added` events that follows no rewrite,
/// and a rewrite that changes `changes`.
fn reaching(changes: &'static str) -> InMemory {
    let model = model()
        .projection(
            ProjectionSpec::new("Adds", |_| Ok(Box::new(Unfollowing)))
                .source(ProjectionSourceSpec::new(counters()).on(["Added"])),
        )
        .rewrite(RewriteSpec::new("Double", "Counter").event(
            Tags::of([changes]),
            |_: &Val, event: &Val, _: &_| {
                let tag = if event.tag() == "Added" { "Added" } else { "Noted" };
                Ok(Ok(Some(msg(tag, "c-1", of(event).n * 2))))
            },
        ));
    InMemory::new(model.build().expect("the model is well defined"))
}

#[test]
#[story]
fn a_rewrite_reaches_a_projection_by_the_tags_it_changes_and_the_projection_takes() {
    let doubled =
        || {
            DynStory::new()
                .given(&counter(), [msg("Added", "c-1", 1), msg("Noted", "c-1", 2)])
                .rewrite(&counter(), "Double", msg("Double", "", 0))
        };
    // It changes only `Noted`, which `Adds` does not take.
    doubled().outcome_on(&reaching("Noted")).unwrap_or_else(|halt| panic!("{halt:?}"));
    // It changes `Added`, which `Adds` takes: the run's handlers refuse the model.
    let Err(Halt::Refused(refused)) = doubled().outcome_on(&reaching("Added")) else {
        panic!("Adds does not follow Double");
    };
    assert_eq!(
        refused.problems,
        [DefinitionProblem::MissingRewriteHandler { projection: "Adds", rewrite: "Double" }]
    );
}

#[test]
fn a_rewrite_with_no_event_handler_reaches_nothing() {
    let model = model()
        .projection(
            ProjectionSpec::new("Adds", |_| Ok(Box::new(Unfollowing)))
                .source(ProjectionSourceSpec::new(counters()).on(["Added"])),
        )
        .rewrite(RewriteSpec::new("Nothing", "Counter"));
    DynStory::new()
        .given(&counter(), [msg("Added", "c-1", 1)])
        .rewrite(&counter(), "Nothing", msg("Nothing", "", 0))
        .state(&counter(), Check::equals(msg("Count", "", 1)))
        .outcome_on(&InMemory::new(model.build().expect("the model is well defined")))
        .unwrap_or_else(|halt| panic!("{halt:?}"));
}

#[test]
#[story]
fn a_rewrite_reaches_a_projection_through_a_view_that_passes_on_what_it_takes() {
    let passing = ViewSpec::new("Passing").source(ViewSourceSpec::new(counters()).on(["Added"]));
    let model = model()
        .view(passing)
        .projection(
            ProjectionSpec::new("Passed", |_| Ok(Box::new(Unfollowing)))
                .source(ProjectionSourceSpec::new(Origin::View("Passing")).on(["Added"])),
        )
        .rewrite(
            RewriteSpec::new("Double", "Counter")
                .event(Tags::of(["Added"]), |_: &Val, event: &Val, _: &_| {
                    Ok(Ok(Some(event.clone())))
                }),
        );
    let Err(Halt::Refused(refused)) = DynStory::new()
        .given(&counter(), [msg("Added", "c-1", 1)])
        .outcome_on(&InMemory::new(model.build().expect("the model is well defined")))
    else {
        panic!("Passed does not follow Double");
    };
    assert_eq!(
        refused.problems,
        [DefinitionProblem::MissingRewriteHandler { projection: "Passed", rewrite: "Double" }]
    );
}

#[test]
fn a_rewrite_whose_handler_dies_changes_nothing() {
    let model = model().rewrite(
        RewriteSpec::new("Blank", "Counter").event(Tags::Any, |_: &Val, _: &Val, _: &_| {
            Ok(Err(Defect::new("Blank returned nothing")))
        }),
    );
    let failed = DynStory::new()
        .given(&counter(), [msg("Added", "c-1", 1)])
        .rewrite(&counter(), "Blank", msg("Blank", "", 0))
        .outcome_on(&InMemory::new(model.build().expect("the model is well defined")))
        .expect_err("the rewrite dies");
    let Halt::Failed(failed) = failed else {
        panic!("the story fails: {failed:?}");
    };
    assert_eq!(failed.reason(), "Rewrite: Blank returned nothing");
    assert_eq!(touched(&failed), [(StreamRef::aggregate("Counter", "c-1"), vec!["Added"])]);
}

/// Upstream: Api.test.ts "a view that guards its reads needs its Layer: a type error, then a
/// DefinitionError": the type error is `ModelBuilder::view`'s (its doc's `compile_fail`). A stream
/// is held to the same.
#[test]
#[story]
fn a_view_or_a_stream_that_guards_its_reads_needs_its_validator() {
    let guarded = ViewSpec::new("Guarded")
        .source(ViewSourceSpec::new(counters()))
        .guarded(ReadGuard::new().rejects());
    let counted = StreamSpec::new("Counted").guarded(ReadGuard::new().context(reader()));
    let refused = problems(model().view(guarded).stream(counted));
    assert_eq!(
        refused,
        [
            DefinitionProblem::UnvalidatedRead {
                entity: BlockRef { kind: BlockKind::View, name: "Guarded" }
            },
            DefinitionProblem::UnvalidatedRead {
                entity: BlockRef { kind: BlockKind::Stream, name: "Counted" }
            },
        ]
    );
    assert_eq!(
        refused[0].to_string(),
        "Guarded declares request contexts or rejections, so it needs its validator: give it one with ReadGuard::validator"
    );
}

#[test]
#[story]
fn a_rewrite_keeps_the_events_it_does_not_change() {
    DynStory::new()
        .given(&counter(), [msg("Added", "c-1", 1), msg("Noted", "c-1", 2)])
        .rewrite(&counter(), "Double", msg("Double", "", 0))
        .state(&counter(), Check::equals(msg("Count", "", 5)))
        .outcome_on(&reaching("Noted"))
        .unwrap_or_else(|halt| panic!("{halt:?}"));
}
