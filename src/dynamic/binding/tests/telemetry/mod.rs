//! A model defined at run time records the same spans: its story is a
//! `Story`, given a recorder the same way.

mod effects;
mod observing;

use crate::block::{Name, Origin, StreamRef};
use crate::dynamic::{
    AggregateSpec, CommandSpec, Fault, ModelSpec, PolicyHandler, PolicySourceSpec, PolicySpec,
    SagaHandler, SagaSpec, Val,
};
use crate::effects::Due;
use crate::story::DynStory;
use crate::telemetry::{
    AttributeValue, Decider, DomainAttribute, RecordedSpan, Recorder, SpanContext, SpanExit,
    SpanName, SpanStatus,
};
use crate::telemetry::{SpanId, SpanKind, TraceId};
use crate::{Effects, Exit, InMemory, Message, Model, story};
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum Value {
    Deposit { account: String, amount: i64 },
    Deposited { amount: i64 },
    Balance { balance: i64 },
}

fn value(val: &Val) -> Result<&Value, Fault> {
    val.downcast_ref::<Value>().ok_or_else(|| Fault::new("not a Value"))
}

fn accounts() -> Model {
    accounts_with(|model| model)
}

pub(super) fn accounts_with(more: impl FnOnce(ModelSpec) -> ModelSpec) -> Model {
    let deposit = CommandSpec::new(
        "Deposit",
        |command: &Val| match value(command)? {
            Value::Deposit { account, .. } => Ok(account.clone()),
            other => Err(Fault::new(format!("{other:?} is not a Deposit"))),
        },
        |_: &Val, command: &Val, _: &_| match value(command)? {
            Value::Deposit { amount, .. } => {
                Ok(Exit::Success(vec![Val::new(Value::Deposited { amount: *amount })]))
            }
            other => Err(Fault::new(format!("{other:?} is not a Deposit"))),
        },
        |state: &Val, _: &[Val], _: &Val| Ok(state.clone()),
    );
    let model = ModelSpec::new("Accounts").aggregate(
        AggregateSpec::new(
            "Account",
            Val::new(Value::Balance { balance: 0 }),
            |state: &mut Val, event: &Val, _: &_| {
                let Value::Deposited { amount } = value(event)? else {
                    return Err(Fault::new("not an event of Account"));
                };
                let amount = *amount;
                match state.make_mut::<Value>() {
                    Some(Value::Balance { balance }) => *balance += amount,
                    _ => return Err(Fault::new("not the state of Account")),
                }
                Ok(())
            },
        )
        .events(["Deposited"])
        .command(deposit),
    );
    more(model).build().expect("the accounts are well defined")
}

/// The span a host language's handler opens inside the policy span, as its
/// own tracer would mint it: the runtime did not start it.
pub(super) fn host_span(policy: &SpanContext) -> SpanContext {
    SpanContext {
        trace_id: TraceId::new(policy.trace_id.as_str()),
        span_id: SpanId::new("host-span"),
        sampled: true,
    }
}

#[test]
#[story]
fn a_model_defined_at_run_time_is_traced_as_a_typed_one() {
    let recorder = Recorder::new();
    let model = InMemory::new(accounts()).telemetry(recorder.clone());
    DynStory::new()
        .when(Val::new(Value::Deposit { account: "a-1", amount: 100 }))
        .then(&StreamRef::aggregate("Account", "a-1"), [Val::new(Value::Deposited { amount: 100 })])
        .replied(Val::new(Value::Balance { balance: 100 }))
        .outcome_on(&model)
        .expect("the story passes");

    let send = one(&recorder, "Domain.send Account.Deposit");
    let decide = one(&recorder, "Domain.decide Account.Deposit");
    assert_eq!(parent(&decide), Some(&send.context));
    assert_eq!(
        decide.attributes,
        vec![
            (DomainAttribute::Aggregate.into(), "Account".into()),
            (DomainAttribute::Command.into(), "Deposit".into()),
            (DomainAttribute::Id.into(), "a-1".into()),
            (DomainAttribute::Stream.into(), "Account/a-1".into()),
            (DomainAttribute::CommandId.into(), "story:1".into()),
            (DomainAttribute::CorrelationId.into(), "story:1".into()),
            (DomainAttribute::Outcome.into(), "accepted".into()),
            (DomainAttribute::Events.into(), 1_i64.into()),
            (DomainAttribute::Version.into(), 1_i64.into()),
        ]
    );
    all_ended_well(&recorder);
}

#[test]
#[story]
fn a_dynamic_story_run_in_a_span_continues_it() {
    let recorder = Recorder::new();
    let test = SpanContext {
        trace_id: TraceId::new("test-trace"),
        span_id: SpanId::new("test-span"),
        sampled: true,
    };
    let model = InMemory::new(accounts()).telemetry(recorder.clone()).continuing(test.clone());
    DynStory::new()
        .when(Val::new(Value::Deposit { account: "a-1", amount: 100 }))
        .then(&StreamRef::aggregate("Account", "a-1"), [Val::new(Value::Deposited { amount: 100 })])
        .outcome_on(&model)
        .expect("the story passes");

    let send = one(&recorder, "Domain.send Account.Deposit");
    let decide = one(&recorder, "Domain.decide Account.Deposit");
    assert_eq!(parent(&send), Some(&test));
    assert_eq!(parent(&decide), Some(&send.context));
    assert_eq!(decide.context.trace_id, test.trace_id);
    all_ended_well(&recorder);
}

#[test]
#[story]
fn what_a_handler_sends_in_a_span_of_its_own_continues_that_span() {
    // A policy that matches each deposit to a-1 on a-2, sending it inside a
    // span the host opened in the policy's (upstream: `Effect.withSpan`
    // around a client's `send`).
    let mirror: PolicyHandler = Rc::new(|_, cx, trigger| {
        Box::pin(async move {
            if trigger.source.key() != "a-1" {
                return;
            }
            let Some(policy) = cx.span().cloned() else {
                return;
            };
            let deposit = Val::new(Value::Deposit { account: "a-2", amount: 1 });
            drop(cx.in_span(host_span(&policy)).send_val(deposit).await);
        })
    });
    let model = accounts_with(|model| {
        model.policy(
            PolicySpec::new("Mirror", move |_| Ok(mirror.clone()))
                .source(PolicySourceSpec::new(Origin::Aggregate(Name::from("Account")))),
        )
    });
    let recorder = Recorder::new();
    DynStory::new()
        .when(Val::new(Value::Deposit { account: "a-1", amount: 100 }))
        .then(&StreamRef::aggregate("Account", "a-1"), [Val::new(Value::Deposited { amount: 100 })])
        .then(&StreamRef::aggregate("Account", "a-2"), [Val::new(Value::Deposited { amount: 1 })])
        .outcome_on(&InMemory::new(model).telemetry(recorder.clone()))
        .expect("the story passes");

    // The reaction to a-1's deposit; the one to a-2's sends nothing.
    let policy = recorder.named(SpanName::Policy("Mirror".into())).remove(0);
    let sends = recorder.named(SpanName::Send(Decider::Aggregate {
        aggregate: "Account".into(),
        command: "Deposit".into(),
    }));
    let [story_send, mirrored] = sends.as_slice() else {
        panic!("two sends, not {sends:?}");
    };
    assert_eq!(parent(story_send), None);
    let host = host_span(&policy.context);
    assert_eq!(parent(mirrored), Some(&host));
    assert_eq!(mirrored.context.trace_id, policy.context.trace_id);
    let decides = recorder.named(SpanName::Decide(Decider::Aggregate {
        aggregate: "Account".into(),
        command: "Deposit".into(),
    }));
    assert_eq!(parent(&decides[1]), Some(&mirrored.context));
    all_ended_well(&recorder);
}

#[test]
#[story]
fn what_a_policy_annotates_is_recorded_on_its_span() {
    let noting: PolicyHandler = Rc::new(|_, cx, trigger| {
        Box::pin(async move {
            cx.annotate("deposit.account", trigger.source.key().to_string());
        })
    });
    let model = accounts_with(|model| {
        model.policy(
            PolicySpec::new("Noting", move |_| Ok(noting.clone()))
                .source(PolicySourceSpec::new(Origin::Aggregate(Name::from("Account")))),
        )
    });
    let recorder = Recorder::new();
    DynStory::new()
        .when(Val::new(Value::Deposit { account: "a-1", amount: 100 }))
        .then(&StreamRef::aggregate("Account", "a-1"), [Val::new(Value::Deposited { amount: 100 })])
        .outcome_on(&InMemory::new(model).telemetry(recorder.clone()))
        .expect("the story passes");

    let policy = one(&recorder, "Domain.policy Noting");
    assert_eq!(policy.attribute("deposit.account"), Some(&"a-1"));
    all_ended_well(&recorder);
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum Till {
    Split { till: String, amount: i64 },
    Taken { amount: i64 },
}

fn till(val: &Val) -> Result<&Till, Fault> {
    val.downcast_ref::<Till>().ok_or_else(|| Fault::new("not a Till"))
}

fn tills(policy: PolicySpec) -> Model {
    let split = CommandSpec::new(
        "Split",
        |command: &Val| match till(command)? {
            Till::Split { till, .. } => Ok(till.clone()),
            other @ Till::Taken { .. } => Err(Fault::new(format!("{other:?} is not a Split"))),
        },
        |_: &Val, command: &Val, _: &_| match till(command)? {
            Till::Split { amount, .. } => Ok(Exit::Success(vec![
                Val::new(Till::Taken { amount: amount / 2 }),
                Val::new(Till::Taken { amount: amount - amount / 2 }),
            ])),
            other @ Till::Taken { .. } => Err(Fault::new(format!("{other:?} is not a Split"))),
        },
        |state: &Val, _: &[Val], _: &Val| Ok(state.clone()),
    );
    ModelSpec::new("Tills")
        .aggregate(
            AggregateSpec::new(
                "Till",
                Val::new(Till::Taken { amount: 0 }),
                |_: &mut Val, _: &Val, _: &_| Ok(()),
            )
            .events(["Taken"])
            .command(split),
        )
        .policy(policy)
        .build()
        .expect("the tills are well defined")
}

#[test]
#[story]
fn a_commit_of_two_events_a_policy_takes_gives_a_policy_span_per_event_under_its_decide() {
    let quiet: PolicyHandler = Rc::new(|_, _, _| Box::pin(async {}));
    let model = tills(
        PolicySpec::new("Tally", move |_| Ok(quiet.clone()))
            .source(PolicySourceSpec::new(Origin::Aggregate(Name::from("Till")))),
    );
    let recorder = Recorder::new();
    DynStory::new()
        .when(Val::new(Till::Split { till: "t-1", amount: 100 }))
        .then(
            &StreamRef::aggregate("Till", "t-1"),
            [Val::new(Till::Taken { amount: 50 }), Val::new(Till::Taken { amount: 50 })],
        )
        .outcome_on(&InMemory::new(model).telemetry(recorder.clone()))
        .expect("the story passes");

    let decide = one(&recorder, "Domain.decide Till.Split");
    let policies = recorder.named(SpanName::Policy("Tally".into()));
    let [first, second] = policies.as_slice() else {
        panic!("a policy span per event, not {policies:?}");
    };
    for policy in [first, second] {
        assert_eq!(policy.kind, SpanKind::Consumer);
        assert_eq!(parent(policy), Some(&decide.context));
    }
    assert_ne!(first.context, second.context);
    all_ended_well(&recorder);
}

#[test]
#[story]
fn what_a_handler_schedules_and_unschedules_in_a_span_of_its_own_continues_that_span() {
    let arming: PolicyHandler = Rc::new(|_, cx, _| {
        Box::pin(async move {
            let Some(policy) = cx.span().cloned() else {
                return;
            };
            let host = cx.in_span(host_span(&policy));
            let deposit = Val::new(Value::Deposit { account: "a-2", amount: 1 });
            host.schedule_val(deposit, Due::after(Duration::from_hours(1)).id("later")).await;
            drop(host.unschedule_on(&StreamRef::aggregate("Account", "a-2"), "later"));
        })
    });
    let model = accounts_with(|model| {
        model.policy(
            PolicySpec::new("Arming", move |_| Ok(arming.clone()))
                .source(PolicySourceSpec::new(Origin::Aggregate(Name::from("Account")))),
        )
    });
    let recorder = Recorder::new();
    DynStory::new()
        .when(Val::new(Value::Deposit { account: "a-1", amount: 100 }))
        .then(&StreamRef::aggregate("Account", "a-1"), [Val::new(Value::Deposited { amount: 100 })])
        .outcome_on(&InMemory::new(model).telemetry(recorder.clone()))
        .expect("the story passes");

    let policy = one(&recorder, "Domain.policy Arming");
    let host = host_span(&policy.context);
    let schedule = one(&recorder, "Domain.schedule Account.Deposit");
    let unschedule = one(&recorder, "Domain.unschedule Account");
    assert_eq!(parent(&schedule), Some(&host));
    assert_eq!(parent(&unschedule), Some(&host));
    assert_eq!(exit(&unschedule), &SpanExit::Success);
    assert_eq!(schedule.context.trace_id, policy.context.trace_id);
    all_ended_well(&recorder);
}

#[test]
#[story]
fn a_saga_run_a_handler_starts_in_a_span_of_its_own_links_to_that_span() {
    let settling: SagaHandler = Rc::new(|_: Effects, _: String, _: Val| {
        Box::pin(async move { Ok(Val::new(Value::Balance { balance: 0 })) })
    });
    let starting: PolicyHandler = Rc::new(|_, cx, _| {
        Box::pin(async move {
            let Some(policy) = cx.span().cloned() else {
                return;
            };
            let input = Val::new(Value::Balance { balance: 0 });
            cx.in_span(host_span(&policy)).start_saga(&Name::from("Settle"), "a-1", input).await;
        })
    });
    let model = accounts_with(|model| {
        model.saga(SagaSpec::new("Settle", move |_| Ok(settling.clone()))).policy(
            PolicySpec::new("Starting", move |_| Ok(starting.clone()))
                .source(PolicySourceSpec::new(Origin::Aggregate(Name::from("Account")))),
        )
    });
    let recorder = Recorder::new();
    DynStory::new()
        .when(Val::new(Value::Deposit { account: "a-1", amount: 100 }))
        .then(&StreamRef::aggregate("Account", "a-1"), [Val::new(Value::Deposited { amount: 100 })])
        .outcome_on(&InMemory::new(model).telemetry(recorder.clone()))
        .expect("the story passes");

    let policy = one(&recorder, "Domain.policy Starting");
    let saga = one(&recorder, "Domain.saga Settle");
    assert_eq!(linked(&saga), vec![&host_span(&policy.context)]);
    all_ended_well(&recorder);
}

/// The one span of a name, or the test fails saying what was recorded.
fn one(recorder: &Recorder, name: &str) -> RecordedSpan {
    let name: SpanName = name.parse().unwrap_or_else(|err| panic!("{err}"));
    recorder.one(&name).unwrap_or_else(|not_one| panic!("{not_one}"))
}

fn parent(span: &RecordedSpan) -> Option<&SpanContext> {
    span.parent.as_ref()
}

fn linked(span: &RecordedSpan) -> Vec<&SpanContext> {
    span.links.iter().map(|link| &link.context).collect()
}

fn text(span: &RecordedSpan, key: DomainAttribute) -> Option<String> {
    match span.attribute(key) {
        Some(AttributeValue::String(text)) => Some(text.clone().into_owned()),
        _ => None,
    }
}

/// How a span ended, or the test fails saying it is still open.
fn exit(span: &RecordedSpan) -> &SpanExit {
    match &span.status {
        SpanStatus::Ended { exit, .. } => exit,
        SpanStatus::Open => panic!("{} is still open", span.name),
    }
}

/// Every span the recorder holds ended, and none was interrupted.
fn all_ended_well(recorder: &Recorder) {
    for span in recorder.spans() {
        assert!(
            matches!(&span.status, SpanStatus::Ended { exit, .. } if *exit != SpanExit::Interrupted),
            "{} did not end well: {:?}",
            span.name,
            span.status
        );
    }
}
