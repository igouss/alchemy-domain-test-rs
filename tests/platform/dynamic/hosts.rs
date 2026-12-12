//! A host by name: a model defined at run time run outside a story, as a
//! binding drives it, by name with `Val`s.

use alchemy_domain_test::dynamic::{
    Name, OperationAdapter, RewriteSpec, SagaHandler, SagaSpec, Val,
};
use alchemy_domain_test::host::{
    Caller, Due, Host, QueryError, SagaError, ScheduleError, SendError, SendOptions, SettleError,
    UnscheduleError, UnscheduleErrorKind, block_on,
};
use alchemy_domain_test::message::{Defect, Exit};
use alchemy_domain_test::model::NotInModel;
use alchemy_domain_test::query::PageOptions;
use alchemy_domain_test::rewrite::RewriteOptions;
use alchemy_domain_test::saga::{Interrupted, SagaStatus};
use alchemy_domain_test::story::story;
use std::rc::Rc;
use std::time::Duration;

use super::{counter, guarded, model, msg, of, score};
use crate::host::settle;

/// The counter, its scorer answering 7, with a rewrite that removes notes.
fn host() -> Host {
    let model = model().rewrite(RewriteSpec::new("Unnote", "Counter").event(
        |_: &Val, event: &Val, _: &_| Ok(Ok((event.tag() != "Noted").then(|| event.clone()))),
    ));
    Host::builder(model.build().expect("the model is well defined"))
        .adapt_operation(
            &score(),
            OperationAdapter::new(|_| async { Ok(Exit::Success(msg("Scored", "", 7))) }),
        )
        .build()
        .unwrap()
}

/// What a counter's state or a total counts.
fn n(value: &Val) -> i64 {
    of(value).n
}

#[test]
fn a_command_by_value_is_decided_its_policy_runs_on_settle_and_everything_reads_by_name() {
    let host = host();
    let receipt = host.send_val(msg("Add", "c-1", 3), SendOptions::id("add-1")).unwrap();
    assert_eq!(n(&receipt.reply), 3);
    assert_eq!(receipt.events.len(), 1);
    // The scoring policy notes the score once the host settles.
    assert_eq!(n(&host.state_on(&counter()).unwrap()), 3);
    settle(&host);
    assert_eq!(n(&host.state_on(&counter()).unwrap()), 10);
    assert_eq!(host.version_on(&counter()).unwrap(), 2);
    let tags: Vec<String> = (host.events_on(&counter()).unwrap().iter())
        .map(|stored| format!("{}#{}", stored.event.tag(), stored.seq))
        .collect();
    assert_eq!(tags, ["Added#1", "Noted#2"]);
    let total = host.view_on(&Name::from("Totals"), "c-1").unwrap();
    assert_eq!(total.as_ref().map(n), Some(10));
    let count = host
        .query_on(
            &Name::from("CountOf"),
            &msg("CountOf", "c-1", 0),
            &PageOptions::default(),
            &Caller::new(),
        )
        .unwrap();
    assert_eq!(n(&count), 10);
    // A resend answers its first receipt.
    let again = host.send_val(msg("Add", "c-1", 3), SendOptions::id("add-1")).unwrap();
    assert_eq!(again.commits, receipt.commits);
}

#[test]
fn a_rewrite_by_name_runs_once_per_id_and_leaves_gaps() {
    let host = host();
    host.send_val(msg("Add", "c-1", 3), SendOptions::default()).unwrap();
    settle(&host);
    let unnote = || {
        host.rewrite_on(
            &counter(),
            &Name::from("Unnote"),
            &msg("Input", "", 0),
            RewriteOptions::id("unnote"),
            &Caller::new(),
        )
    };
    let first = unnote().unwrap();
    assert_eq!(first.changed, 1);
    assert_eq!(unnote().unwrap(), first);
    host.rewritten(&first).unwrap();
    let seqs: Vec<u64> =
        (host.events_on(&counter()).unwrap().iter()).map(|stored| stored.seq).collect();
    assert_eq!(seqs, [1]);
    assert_eq!(n(&host.state_on(&counter()).unwrap()), 3);
}

#[test]
#[story]
fn a_command_scheduled_by_value_fires_when_due_unless_cancelled() {
    let host = host();
    let due = |id: &str| Due::after(Duration::from_secs(60)).id(id);
    let fires = (host.schedule_val(msg("Add", "c-1", 2), due("fires"), &Caller::new())).unwrap();
    assert_eq!(fires.command_id, "fires");
    host.schedule_val(msg("Add", "c-1", 5), due("cancelled"), &Caller::new()).unwrap();
    host.unschedule_on(&counter(), "cancelled", &Caller::new()).unwrap();
    assert_eq!(host.next_wake(), Some(fires.at));
    host.advance(Duration::from_secs(60));
    settle(&host);
    // The added 2, and the score its policy noted.
    assert_eq!(n(&host.state_on(&counter()).unwrap()), 9);
    assert_eq!(
        host.unschedule_on(&counter(), "fires", &Caller::new()),
        Err(UnscheduleError {
            kind: UnscheduleErrorKind::AlreadyExecuted,
            stream: counter(),
            command_id: "fires",
        })
    );
}

#[test]
fn a_saga_by_name_waits_for_its_signal_and_its_result_is_read() {
    let host = host();
    let waiter = Name::from("Waiter");
    host.start_on(&waiter, "w-1", msg("Input", "", 0), &Caller::new()).unwrap();
    settle(&host);
    assert_eq!(host.status_on(&waiter, "w-1").unwrap(), SagaStatus::Running);
    host.signal_on(&waiter, "w-1", &Name::from("Go"), msg("Go", "", 5)).unwrap();
    settle(&host);
    let done = block_on(host.result_on(&waiter, "w-1")).unwrap();
    assert_eq!(n(&done), 5);
}

#[test]
fn a_host_callbacks_fault_halts_the_host_and_every_later_operation_answers_it() {
    let host = host();
    let halting = "a host callback failed: decide threw";
    let boom = host.send_val(msg("Boom", "c-1", 1), SendOptions::default());
    let Err(SendError::Faulted(fault)) = boom else {
        panic!("expected the fault, got {boom:?}");
    };
    assert_eq!(fault.message(), "decide threw");
    let settled = block_on(host.settle());
    let Err(settled @ SettleError::Faulted(_)) = settled else {
        panic!("expected the fault, got {settled:?}");
    };
    assert_eq!(settled.to_string(), halting);
    let add = host.send_val(msg("Add", "c-1", 1), SendOptions::default());
    let Err(add @ SendError::Faulted(_)) = add else {
        panic!("expected the fault, got {add:?}");
    };
    assert_eq!(add.to_string(), halting);
    let count = host.query_on(
        &Name::from("CountOf"),
        &msg("CountOf", "c-1", 0),
        &PageOptions::default(),
        &Caller::new(),
    );
    let Err(count @ QueryError::Faulted(_)) = count else {
        panic!("expected the fault, got {count:?}");
    };
    assert_eq!(count.to_string(), halting);
}

#[test]
fn a_name_the_model_does_not_have_is_not_in_it() {
    let host = host();
    let nowhere = Name::from("Nowhere");
    let view = host.view_on(&nowhere, "c-1").unwrap_err();
    assert_eq!(view.to_string(), "the model Counter has no view Nowhere");
    let query =
        host.query_on(&nowhere, &msg("Input", "", 0), &PageOptions::default(), &Caller::new());
    let Err(QueryError::NotInModel(why)) = query else {
        panic!("expected the query not in the model, got {query:?}");
    };
    assert_eq!(why.to_string(), "the model Counter has no query Nowhere");
    let saga = host.status_on(&nowhere, "w-1").unwrap_err();
    assert_eq!(saga.to_string(), "the model Counter has no saga Nowhere");
    let result = block_on(host.result_on(&nowhere, "w-1"));
    let Err(SagaError::NotInModel(why @ NotInModel::Absent { .. })) = result else {
        panic!("expected the saga not in the model, got {result:?}");
    };
    assert_eq!(why.to_string(), "the model Counter has no saga Nowhere");
    let undecided = "nothing in the model Counter decides Nowhere: list it in its aggregate's \
                     commands, or host the decision of it";
    let sent = host.send_val(msg("Nowhere", "c-1", 1), SendOptions::default());
    let Err(SendError::NotInModel(why @ NotInModel::Undecided { .. })) = sent else {
        panic!("expected the command not in the model, got {sent:?}");
    };
    assert_eq!(why.to_string(), undecided);
    let due = Due::after(Duration::from_secs(60));
    let scheduled = host.schedule_val(msg("Nowhere", "c-1", 1), due, &Caller::new());
    let Err(ScheduleError::NotInModel(why @ NotInModel::Undecided { .. })) = scheduled else {
        panic!("expected the command not in the model, got {scheduled:?}");
    };
    assert_eq!(why.to_string(), undecided);
}

/// A run that dies with an outage: a value, said as "503".
fn failing() -> SagaHandler {
    Rc::new(|cx: alchemy_domain_test::effects::Effects, _: String, _: Val| {
        Box::pin(async move { cx.defect(Defect::with_val("503", msg("Outage", "", 503))).await })
    })
}

#[test]
fn a_died_run_keeps_the_val_it_died_with() {
    let host = Host::builder(
        model()
            .saga(SagaSpec::new("Failing", |_| Ok(failing())))
            .build()
            .expect("the model is well defined"),
    )
    .build()
    .unwrap();
    let failing = Name::from("Failing");
    host.start_on(&failing, "f-1", Val::unit(), &Caller::default()).unwrap();
    settle(&host);
    let Ok(SagaStatus::Died(defect)) = host.status_on(&failing, "f-1") else {
        panic!("the run died");
    };
    assert_eq!(defect.message(), "503");
    assert_eq!(defect.val().map(n), Some(503));
    assert_eq!(host.deaths()[0].defect.val().map(n), Some(503));
}

/// Waits to go; interrupted, it notes the counter (its compensation) and
/// ends interrupted.
fn compensating() -> SagaHandler {
    Rc::new(|cx: alchemy_domain_test::effects::Effects, _: String, _: Val| {
        Box::pin(async move {
            let Err(Interrupted) = cx.wait_signal(&Name::from("Go")).await else {
                return Ok(Val::unit());
            };
            let _ = cx.send_val(msg("Note", "c-1", 1)).await;
            cx.interrupted().await
        })
    })
}

#[test]
fn an_interrupted_run_compensates_where_it_waits_and_ends_interrupted() {
    let host = Host::builder(
        model()
            .saga(SagaSpec::new("Compensating", |_| Ok(compensating())))
            .build()
            .expect("the model is well defined"),
    )
    .build()
    .unwrap();
    let saga = Name::from("Compensating");
    host.start_on(&saga, "k-1", Val::unit(), &Caller::default()).unwrap();
    settle(&host);
    assert_eq!(host.status_on(&saga, "k-1"), Ok(SagaStatus::Running));
    host.interrupt_on(&saga, "k-1").unwrap();
    settle(&host);
    assert_eq!(host.status_on(&saga, "k-1"), Ok(SagaStatus::Interrupted));
    let tags: Vec<String> = (host.events_on(&counter()).unwrap().iter())
        .map(|stored| stored.event.tag().to_string())
        .collect();
    assert_eq!(tags, ["Noted"]);
    assert_eq!(host.deaths(), []);
}

/// Registers a compensation that notes the counter, then waits to go; interrupted, it ends
/// interrupted and leaves the undoing to what it registered.
fn registering() -> SagaHandler {
    Rc::new(|cx: alchemy_domain_test::effects::Effects, _: String, _: Val| {
        Box::pin(async move {
            cx.compensate(|cx| async move {
                let _ = cx.send_val(msg("Note", "c-1", 1)).await;
            })
            .await;
            let Err(Interrupted) = cx.wait_signal(&Name::from("Go")).await else {
                return Ok(Val::unit());
            };
            cx.interrupted().await
        })
    })
}

#[test]
fn a_run_defined_at_run_time_runs_the_compensation_it_registered_when_interrupted() {
    let host = Host::builder(
        model()
            .saga(SagaSpec::new("Registering", |_| Ok(registering())))
            .build()
            .expect("the model is well defined"),
    )
    .build()
    .unwrap();
    let saga = Name::from("Registering");
    host.start_on(&saga, "k-1", Val::unit(), &Caller::default()).unwrap();
    settle(&host);
    assert_eq!(host.events_on(&counter()).unwrap(), []);
    host.interrupt_on(&saga, "k-1").unwrap();
    settle(&host);
    assert_eq!(host.status_on(&saga, "k-1"), Ok(SagaStatus::Interrupted));
    let tags: Vec<String> = (host.events_on(&counter()).unwrap().iter())
        .map(|stored| stored.event.tag().to_string())
        .collect();
    assert_eq!(tags, ["Noted"]);
    assert_eq!(host.deaths(), []);
}
/// A view and a stream defined at run time that guard their reads, judged by the reader a host
/// is given by name: only "sam" reads them, and a reader is one they declare.
#[test]
fn a_view_and_a_stream_by_name_are_read_as_their_validators_judge_the_caller() {
    let host = Host::builder(guarded().build().expect("the model is well defined"))
        .adapt_operation(
            &score(),
            OperationAdapter::new(|_| async { Ok(Exit::Success(msg("Scored", "", 7))) }),
        )
        .build()
        .unwrap();
    host.send_val(msg("Add", "c-1", 3), SendOptions::default()).unwrap();
    settle(&host);
    let (view, stream) = (Name::from("Guarded"), Name::from("Counted"));
    let (sam, kim) = (
        Caller::new().provide_named("Reader", "sam"),
        Caller::new().provide_named("Reader", "kim"),
    );
    assert_eq!(host.view_as_on(&view, "c-1", &sam).unwrap().as_ref().map(n), Some(10));
    let latest = host.peek_as_on(&stream, "c-1", &sam).unwrap().expect("an entry");
    assert_eq!((latest.event.tag(), latest.seq), ("Noted", 2));
    let entries = host.entries_as_on(&stream, "c-1", &sam).unwrap();
    assert_eq!(entries.iter().map(|entry| n(&entry.event)).collect::<Vec<_>>(), [3, 7]);
    let refused = [
        host.view_as_on(&view, "c-1", &kim).map(|_| ()),
        host.peek_as_on(&stream, "c-1", &kim).map(|_| ()),
        host.entries_as_on(&stream, "c-1", &kim).map(|_| ()),
    ];
    for read in refused {
        let Err(QueryError::Rejected(rejection)) = read else {
            panic!("kim is refused, got {read:?}");
        };
        assert_eq!(rejection.tag(), "NotYours");
    }
    let Err(QueryError::Defect(defect)) = host.entries_as_on(&stream, "c-1", &Caller::new()) else {
        panic!("a read with no reader dies");
    };
    assert_eq!(
        defect.to_string(),
        "Counted needs the request context Reader, and was read without it"
    );
}
