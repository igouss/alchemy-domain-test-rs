//! Stories of the `Counter` model: its commands, saga, view, query and
//! stubbed operation, a host callback that faults, and the clock.

use super::{counter, failure, in_memory, msg, of, recording, score};
use crate::aggregate::CommandIdReused;
use crate::block::{Name, Origin, StreamRef};
use crate::driver::InMemory;
use crate::dynamic::{
    Advance, AggregateSpec, CommandSpec, Fault, Halt, ModelSpec, OperationRef, PolicyHandler,
    PolicySourceSpec, PolicySpec, Val,
};
use crate::message::{Defect, Exit, Message};
use crate::query::PageOptions;
use crate::saga::SagaStatus;
use crate::snapshot::assert_snapshot;
use crate::story::DynStory;
use crate::story::any_order;
use crate::story::dialect::{Dialect, RustDialect, Term};
use crate::story::step::Check;
use crate::story::story;
use crate::time::ClockAt;
use std::rc::Rc;

#[test]
fn a_model_defined_at_run_time_runs_its_story() {
    DynStory::new()
        .when(msg("Add", "c-1", 2))
        .then(&counter(), [msg("Added", "c-1", 2)])
        .replied(msg("Count", "", 2))
        .call(&score(), Check::equals(msg("Score", "c-1", 2)))
        .succeed(&score(), msg("Scored", "", 7))
        .then(&counter(), [msg("Noted", "c-1", 7)])
        .state(&counter(), Check::equals(msg("Count", "", 9)))
        .view("Totals", "c-1", Check::equals(msg("Total", "", 9)))
        .query(
            "CountOf",
            msg("Ask", "c-1", 0),
            PageOptions::new(),
            Check::matching(Val::new("a count of 9"), |count| of(count).n == 9),
        )
        .when(msg("Add", "c-1", 0))
        .rejected(msg("NotPositive", "c-1", 0))
        .outcome_on(&in_memory())
        .unwrap_or_else(|halt| panic!("{halt:?}"));
}

#[test]
fn a_saga_of_a_model_defined_at_run_time_waits_for_its_signal() {
    DynStory::new()
        .start("Waiter", "w-1", msg("Start", "", 0))
        .saga("Waiter", "w-1", SagaStatus::Running)
        .signal("Waiter", "w-1", "Go", msg("Go", "", 3))
        .saga("Waiter", "w-1", SagaStatus::Completed(msg("Done", "", 3)))
        .outcome_on(&in_memory())
        .unwrap_or_else(|halt| panic!("{halt:?}"));
}

#[test]
fn a_failing_check_shows_what_it_expected() {
    let failed = failure(
        &DynStory::new()
            .when(msg("Add", "c-1", 2))
            .then(&counter(), [msg("Added", "c-1", 2)])
            .call(&score(), Check::equals(msg("Score", "c-1", 2)))
            .succeed(&score(), msg("Scored", "", 1))
            .then(&counter(), [msg("Noted", "c-1", 1)])
            .state(&counter(), Check::equals(msg("Count", "", 5))),
    );
    assert_eq!(failed.reason(), "State: Counter/c-1\n  expected Count(5)\n  actual   Count(3)");
}

#[test]
fn a_host_callback_that_faults_halts_the_run() {
    let halted = DynStory::new().when(msg("Boom", "c-1", 1)).outcome_on(&in_memory());
    let Err(Halt::Faulted(fault)) = halted else {
        panic!("expected the run to halt with a fault, got {halted:?}");
    };
    assert_eq!(fault.message(), "decide threw");
    assert_eq!(
        fault.payload().and_then(|payload| payload.downcast_ref::<&str>()),
        Some(&"the host's error")
    );
}

#[test]
fn a_command_whose_target_faults_halts_the_run_before_it_is_sent() {
    let model = ModelSpec::new("Lost")
        .aggregate(
            AggregateSpec::new(
                "Counter",
                msg("Count", "", 0),
                |_: &mut Val, _: &Val, _: &_| Ok(()),
            )
            .command(CommandSpec::new(
                "Add",
                |_: &Val| Err(Fault::new("target threw")),
                |_: &Val, _: &Val, _: &_| Ok(Exit::Success(Vec::new())),
                |state: &Val, _: &[Val], _: &Val| Ok(state.clone()),
            )),
        )
        .build()
        .expect("the model is well defined");
    let halted = DynStory::new().when(msg("Add", "c-1", 1)).outcome_on(&InMemory::new(model));
    let Err(Halt::Faulted(fault)) = halted else {
        panic!("expected the run to halt with a fault, got {halted:?}");
    };
    assert_eq!(fault.message(), "target threw");
}

// Kernel.ts dies with `UnhandledCommand` when no handler decides the command.
#[test]
fn a_command_whose_decide_dies_fails_its_step_and_records_nothing() {
    let model = ModelSpec::new("Unhandled")
        .aggregate(
            AggregateSpec::new(
                "Counter",
                msg("Count", "", 0),
                |_: &mut Val, _: &Val, _: &_| Ok(()),
            )
            .command(CommandSpec::new(
                "Add",
                |_: &Val| Ok("c-1".to_string()),
                |_: &Val, _: &Val, _: &_| {
                    Ok(Exit::Die(Defect::new("DefinitionError: Counter does not handle 'Add'")))
                },
                |state: &Val, _: &[Val], _: &Val| Ok(state.clone()),
            )),
        )
        .build()
        .expect("the model is well defined");
    let outcome = DynStory::new().when(msg("Add", "c-1", 1)).outcome_on(&InMemory::new(model));
    let Err(Halt::Failed(failed)) = outcome else {
        panic!("expected the story to fail, got {outcome:?}");
    };
    assert_eq!(failed.reason(), "When: DefinitionError: Counter does not handle 'Add'");
    assert!(failed.events().iter().all(|(_, tags)| tags.is_empty()));
}

#[test]
fn a_call_to_an_operation_the_model_does_not_declare_dies() {
    let undeclared = OperationRef::new("Other", "op");
    let handler: PolicyHandler = Rc::new(move |_, cx: crate::effects::Effects, _| {
        let undeclared = undeclared.clone();
        Box::pin(async move {
            drop(cx.call_op(&undeclared, msg("Ask", "", 0)).await);
        })
    });
    let model = ModelSpec::new("Calls")
        .aggregate(
            AggregateSpec::new(
                "Counter",
                msg("Count", "", 0),
                |_: &mut Val, _: &Val, _: &_| Ok(()),
            )
            .command(recording("Add", "Added")),
        )
        .policy(
            PolicySpec::new("Calling", move |_| Ok(handler.clone()))
                .source(PolicySourceSpec::new(Origin::Aggregate(Name::from("Counter")))),
        )
        .build()
        .expect("the model is well defined");
    let outcome = DynStory::new()
        .when(msg("Add", "c-1", 1))
        .then(&counter(), [msg("Added", "c-1", 1)])
        .outcome_on(&InMemory::new(model));
    let Err(Halt::Failed(failed)) = outcome else {
        panic!("expected the story to fail, got {outcome:?}");
    };
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy Calling ← Added (Counter/c-1#1) died: the model Calls has no external operation Other.op"
    );
}

#[test]
fn a_clock_step_at_what_is_not_a_time_fails() {
    let failed = failure(&DynStory::new().clock(ClockAt::parse("next tuesday")));
    assert_eq!(failed.reason(), "Clock: next tuesday is not a time");
}

#[test]
#[story]
fn the_clock_only_moves_forward_by_a_duration() {
    let failed = failure(&DynStory::new().advance(Advance::millis(-3_600_000)));
    assert_eq!(failed.reason(), "Advance: the clock only moves forward, not by -1h");
    assert_snapshot!("the_clock_only_moves_forward_by_a_duration_failed", failed.to_string());
    let failed = failure(&DynStory::new().advance(Advance::invalid("Infinity".into())));
    assert_eq!(failed.reason(), "Advance: Infinity is not a duration");
    assert_snapshot!("the_clock_only_moves_forward_by_a_duration_failed_2", failed.to_string());
}

#[test]
fn replied_after_a_query_asserts_nothing_it_could_see() {
    // A typed story cannot write this (`replied` follows only a `when`); a
    // story built at run time can, and its step fails.
    let failed = failure(
        &DynStory::new()
            .query(
                "CountOf",
                msg("Ask", "c-1", 0),
                PageOptions::new(),
                Check::equals(msg("Count", "c-1", 0)),
            )
            .replied(msg("Count", "", 0)),
    );
    assert_eq!(
        failed.reason(),
        "Replied: the last step asked a query; replied asserts a command's reply"
    );
}

/// An event tagged apart from its variant's name.
#[derive(Clone, Debug, PartialEq, Message)]
enum TabEvent {
    #[message(tag = "TabOpened")]
    Opened,
}

/// A command tagged apart from its struct's name.
#[derive(Clone, Debug, PartialEq, Message)]
#[message(tag = "OpenTab")]
struct Open;

#[test]
fn a_derived_message_tagged_apart_from_its_name_is_named_by_its_tag() {
    let model = ModelSpec::new("Tabs")
        .aggregate(
            AggregateSpec::new("Tab", Val::new(()), |_: &mut Val, _: &Val, _: &_| Ok(()))
                .events(["TabOpened"])
                .command(CommandSpec::new(
                    "OpenTab",
                    |_: &Val| Ok("t-1".to_string()),
                    |_: &Val, _: &Val, _: &_| Ok(Exit::Success(vec![Val::new(TabEvent::Opened)])),
                    |state: &Val, _: &[Val], _: &Val| Ok(state.clone()),
                )),
        )
        .build()
        .expect("the model is well defined");
    DynStory::new()
        .when(Val::new(Open))
        .then(&StreamRef::aggregate("Tab", "t-1"), [Val::new(TabEvent::Opened)])
        .outcome_on(&InMemory::new(model))
        .unwrap_or_else(|halt| panic!("{halt:?}"));
}

/// Says a reused command id as its language would: a `Reused` message.
struct Scripted;

impl Dialect for Scripted {
    fn reused(&self, _: &CommandIdReused) -> Result<Val, Fault> {
        Ok(msg("Reused", "", 0))
    }
}

#[test]
fn a_rejected_step_compares_a_reused_command_id_in_the_dialects_form() {
    DynStory::new()
        .dialect(Scripted)
        .when_as("note-1", msg("Note", "c-1", 1))
        .then(&counter(), [msg("Noted", "c-1", 1)])
        .when_as("note-1", msg("Note", "c-1", 2))
        .rejected(msg("Reused", "", 0))
        .outcome_on(&in_memory())
        .unwrap_or_else(|halt| panic!("{halt:?}"));
}

#[test]
fn a_black_box_story_asserts_what_a_client_sees_and_a_whole_one_every_committed_event() {
    let model = || {
        ModelSpec::new("Recording")
            .aggregate(
                AggregateSpec::new(
                    "Counter",
                    msg("Count", "", 0),
                    |_: &mut Val, _: &Val, _: &_| Ok(()),
                )
                .command(recording("Add", "Added")),
            )
            .build()
            .expect("the model is well defined")
    };
    DynStory::black_box()
        .when(msg("Add", "c-1", 1))
        .replied(msg("Count", "", 0))
        .check_on(&InMemory::new(model()));
    let outcome = DynStory::new()
        .when(msg("Add", "c-1", 1))
        .replied(msg("Count", "", 0))
        .outcome_on(&InMemory::new(model()));
    let Err(Halt::Failed(failed)) = outcome else {
        panic!("expected the story to fail, got {outcome:?}");
    };
    assert_snapshot!(
        "a_black_box_story_asserts_what_a_client_sees_and_a_whole_one_every_committed_event",
        failed.to_string()
    );
}

/// Shows values in angle brackets, and names groups in camel case.
struct Angled;

impl Dialect for Angled {
    fn show(&self, value: &Val) -> String {
        format!("<{value:?}>")
    }
    fn brief(&self, value: &Val) -> String {
        value.tag().to_string()
    }
    fn list(&self, shown: &[String]) -> String {
        format!("[{}]", shown.join(","))
    }
    fn term(&self, term: Term) -> &'static str {
        match term {
            Term::AnyOrder => "anyOrder",
            Term::AnyOrderBrief => "any",
            Term::AnyOrderStep => "Story.anyOrder(...)",
            other => RustDialect.term(other),
        }
    }
}

#[test]
fn a_dialect_writes_the_report() {
    let failed = failure(
        &DynStory::new()
            .dialect(Angled)
            .when(msg("Add", "c-1", 2))
            .then(&counter(), [any_order([msg("Added", "c-1", 3)])]),
    );
    assert_eq!(
        failed.reason(),
        "Then: on Counter/c-1\n  expected [anyOrder(<Added(3)>)]\n  actual   [<Added(2)>]"
    );
    assert_snapshot!("a_dialect_writes_the_report", failed.to_string());
}
