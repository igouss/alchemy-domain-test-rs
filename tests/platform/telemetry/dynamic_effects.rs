//! What a host's handler calls, rewrites and compacts through effects in a
//! span of its own continues that span, as what it sends and schedules does.

use super::dynamic::{Value, accounts_with, host_span};
use super::*;
use alchemy_domain_test::dynamic::{
    BatchVal, Check, CompactionHandler, CompactionSpec, DynStory, Fault, Name, OperationRef,
    OperationSpec, Origin, PolicyHandler, PolicySourceSpec, PolicySpec, RewriteSpec, StreamRef,
    Val,
};
use alchemy_domain_test::message::Defect;
use alchemy_domain_test::rewrite::RewriteOptions;
use alchemy_domain_test::telemetry::SpanKind;
use std::rc::Rc;

#[test]
#[story]
fn what_a_handler_calls_in_a_span_of_its_own_continues_that_span() {
    let score = OperationRef::new("Scorer", "score");
    let scoring: PolicyHandler = {
        let score = score.clone();
        Rc::new(move |_, cx, trigger| {
            let score = score.clone();
            Box::pin(async move {
                let Some(policy) = cx.span().cloned() else {
                    return;
                };
                let host = cx.in_span(host_span(&policy));
                drop(host.call_op(&score, trigger.event.clone()).await);
            })
        })
    };
    let model = accounts_with(|model| {
        model.operation(OperationSpec::new("Scorer", "score")).policy(
            PolicySpec::new("Scoring", move |_| Ok(scoring.clone()))
                .source(PolicySourceSpec::new(Origin::Aggregate(Name::from("Account")))),
        )
    });
    let recorder = Recorder::new();
    DynStory::new()
        .when(Val::new(Value::Deposit { account: "a-1", amount: 100 }))
        .then(&StreamRef::aggregate("Account", "a-1"), [Val::new(Value::Deposited { amount: 100 })])
        .call(&score, Check::equals(Val::new(Value::Deposited { amount: 100 })))
        .succeed(&score, Val::new(Value::Balance { balance: 0 }))
        .outcome_on(&InMemory::new(model).telemetry(recorder.clone()).stub_operation(&score))
        .expect("the story passes");

    let policy = one(&recorder, "Domain.policy Scoring");
    let host = host_span(&policy.context);
    let external = one(&recorder, "Domain.external Scorer.score");
    assert_eq!((external.kind, parent(&external)), (SpanKind::Client, Some(&host)));
    assert_eq!(external.context.trace_id, policy.context.trace_id);
    all_ended_well(&recorder);
}

/// Rolls an account up into one deposit of its balance.
struct BroughtForward;

impl CompactionHandler for BroughtForward {
    fn rollup(&self, state: &Val, _: &str, _: u64) -> Result<Vec<Val>, Fault> {
        match state.downcast_ref::<Value>() {
            Some(Value::Balance { balance }) => {
                Ok(vec![Val::new(Value::Deposited { amount: *balance })])
            }
            _ => Err(Fault::new("not the state of Account")),
        }
    }
    fn archive(&self, _: &BatchVal<'_>) -> Result<(), Defect> {
        Ok(())
    }
}

#[test]
#[story]
fn what_a_handler_rewrites_and_compacts_in_a_span_of_its_own_continues_that_span() {
    let revising: PolicyHandler = Rc::new(|_, cx, _| {
        Box::pin(async move {
            let Some(policy) = cx.span().cloned() else {
                return;
            };
            let host = cx.in_span(host_span(&policy));
            let a2 = StreamRef::aggregate("Account", "a-2");
            let recount = Name::from("Recount");
            drop(host.rewrite_on(&a2, &recount, &Val::unit(), RewriteOptions::default()).await);
            drop(host.compact_on(&a2, &Name::from("BringForward")).await);
        })
    });
    let model = accounts_with(|model| {
        model
            .rewrite(RewriteSpec::new("Recount", "Account"))
            .compaction(CompactionSpec::new("BringForward", "Account", |_| {
                Ok(Rc::new(BroughtForward))
            }))
            .policy(
                PolicySpec::new("Revising", move |_| Ok(revising.clone()))
                    .source(PolicySourceSpec::new(Origin::Aggregate(Name::from("Account")))),
            )
    });
    let recorder = Recorder::new();
    DynStory::new()
        .when(Val::new(Value::Deposit { account: "a-1", amount: 100 }))
        .then(&StreamRef::aggregate("Account", "a-1"), [Val::new(Value::Deposited { amount: 100 })])
        .outcome_on(&InMemory::new(model).telemetry(recorder.clone()))
        .expect("the story passes");

    let policy = one(&recorder, "Domain.policy Revising");
    let host = host_span(&policy.context);
    let rewrite = one(&recorder, "Domain.rewrite Account.Recount");
    let compact = one(&recorder, "Domain.compact Account.BringForward");
    for revision in [&rewrite, &compact] {
        assert_eq!((revision.kind, parent(revision)), (SpanKind::Client, Some(&host)));
        assert_eq!(revision.context.trace_id, policy.context.trace_id);
        assert_eq!(exit(revision), &SpanExit::Success);
    }
    all_ended_well(&recorder);
}
