//! A model defined at run time records the same spans: its `DynStory` is a
//! `Story`, given a recorder the same way.

use super::*;
use alchemy_domain_test::dynamic::{
    AggregateSpec, CommandSpec, DynEffects, DynScenario, Fault, ModelSpec, Name, Origin,
    PolicyHandler, PolicySourceSpec, PolicySpec, StreamRef, Val,
};
use alchemy_domain_test::telemetry::{SpanId, TraceId};
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum Value {
    Deposit { account: String, amount: i64 },
    Deposited { amount: i64 },
    Balance { balance: i64 },
}

fn value(val: &Val) -> Result<&Value, Fault> {
    val.downcast_ref::<Value>()
        .ok_or_else(|| Fault::new("not a Value"))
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
                Ok(Ok(vec![Val::new(Value::Deposited { amount: *amount })]))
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
fn host_span(policy: &SpanContext) -> SpanContext {
    SpanContext {
        trace_id: TraceId::new(policy.trace_id.as_str()),
        span_id: SpanId::new("host-span"),
        sampled: true,
    }
}

#[test]
fn a_model_defined_at_run_time_is_traced_as_a_typed_one() {
    let recorder = Recorder::new();
    let story = Story::new(accounts()).telemetry(recorder.clone());
    DynScenario::new()
        .when(Val::new(Value::Deposit {
            account: "a-1".into(),
            amount: 100,
        }))
        .then(
            &StreamRef::aggregate("Account", "a-1"),
            [Val::new(Value::Deposited { amount: 100 })],
        )
        .replied(Val::new(Value::Balance { balance: 100 }))
        .outcome(&story)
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
fn a_dynamic_story_run_in_a_span_continues_it() {
    let recorder = Recorder::new();
    let test = SpanContext {
        trace_id: TraceId::new("test-trace"),
        span_id: SpanId::new("test-span"),
        sampled: true,
    };
    let story = Story::new(accounts())
        .telemetry(recorder.clone())
        .continuing(test.clone());
    DynScenario::new()
        .when(Val::new(Value::Deposit {
            account: "a-1".into(),
            amount: 100,
        }))
        .then(
            &StreamRef::aggregate("Account", "a-1"),
            [Val::new(Value::Deposited { amount: 100 })],
        )
        .outcome(&story)
        .expect("the story passes");

    let send = one(&recorder, "Domain.send Account.Deposit");
    let decide = one(&recorder, "Domain.decide Account.Deposit");
    assert_eq!(parent(&send), Some(&test));
    assert_eq!(parent(&decide), Some(&send.context));
    assert_eq!(decide.context.trace_id, test.trace_id);
    all_ended_well(&recorder);
}

#[test]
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
            let deposit = Val::new(Value::Deposit {
                account: "a-2".into(),
                amount: 1,
            });
            drop(cx.in_span(host_span(&policy)).send_val(deposit).await);
        })
    });
    let model = accounts_with(|model| {
        model.policy(
            PolicySpec::new("Mirror", move |_| Ok(mirror.clone())).source(PolicySourceSpec::new(
                Origin::Aggregate(Name::from("Account")),
            )),
        )
    });
    let recorder = Recorder::new();
    DynScenario::new()
        .when(Val::new(Value::Deposit {
            account: "a-1".into(),
            amount: 100,
        }))
        .then(
            &StreamRef::aggregate("Account", "a-1"),
            [Val::new(Value::Deposited { amount: 100 })],
        )
        .then(
            &StreamRef::aggregate("Account", "a-2"),
            [Val::new(Value::Deposited { amount: 1 })],
        )
        .outcome(&Story::new(model).telemetry(recorder.clone()))
        .expect("the story passes");

    // The reaction to a-1's deposit; the one to a-2's sends nothing.
    let policy = recorder.named("Domain.policy Mirror").remove(0);
    let sends = recorder.named("Domain.send Account.Deposit");
    let [story_send, mirrored] = sends.as_slice() else {
        panic!("two sends, not {sends:?}");
    };
    assert_eq!(parent(story_send), None);
    let host = host_span(&policy.context);
    assert_eq!(parent(mirrored), Some(&host));
    assert_eq!(mirrored.context.trace_id, policy.context.trace_id);
    let decides = recorder.named("Domain.decide Account.Deposit");
    assert_eq!(parent(&decides[1]), Some(&mirrored.context));
    all_ended_well(&recorder);
}
