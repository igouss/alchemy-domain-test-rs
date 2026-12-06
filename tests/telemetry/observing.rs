//! Blocks whose host implementation observes itself, as upstream's
//! `Saga.toLayer` and `ExternalSystem.toLayer` do: the runtime records
//! neither their spans nor their metrics, and hands the implementation what
//! it traces with instead.

use super::dynamic::{Value, accounts_with};
use super::*;
use alchemy_domain_test::dynamic::{
    DynEffects, DynScenario, DynStory, Name, OperationAdapter, OperationRef, OperationSpec, Origin,
    PolicyHandler, PolicySourceSpec, PolicySpec, RunCause, SagaHandler, SagaSpec, StreamRef, Val,
};
use alchemy_domain_test::message::Exit;
use alchemy_domain_test::saga::SagaStatus;
use alchemy_domain_test::telemetry::{Counter, SpanId, TraceId};
use std::cell::RefCell;
use std::rc::Rc;

/// What a saga run's handler is told: its cause, and the span the runtime runs it in.
type Told = (Option<RunCause>, Option<SpanContext>);

fn context(trace: &str, span: &str) -> SpanContext {
    SpanContext {
        trace_id: TraceId::new(trace),
        span_id: SpanId::new(span),
        sampled: true,
    }
}

fn deposit(account: &str, amount: i64) -> Val {
    Val::new(Value::Deposit {
        account: account.into(),
        amount,
    })
}

fn deposited(amount: i64) -> Val {
    Val::new(Value::Deposited { amount })
}

fn balance() -> Val {
    Val::new(Value::Balance { balance: 0 })
}

#[test]
fn a_saga_that_observes_its_runs_is_told_its_cause_and_the_runtime_records_no_run() {
    // What the handler is told, and the span it opens for its run (as
    // upstream's `observeRun` does), around what it sends.
    let told: Rc<RefCell<Vec<Told>>> = Rc::default();
    let run_span = context("run-trace", "run-span");
    let echo = {
        let told = told.clone();
        let run_span = run_span.clone();
        SagaSpec::new("Echo", move |_| {
            let told = told.clone();
            let run_span = run_span.clone();
            let handler: SagaHandler = Rc::new(move |cx, _, _| {
                told.borrow_mut().push((cx.run_cause(), cx.span().cloned()));
                let cx = cx.in_span(run_span.clone());
                Box::pin(async move {
                    drop(cx.send_val(deposit("a-1", 7)).await);
                    Ok(balance())
                })
            });
            Ok(handler)
        })
        .observes_runs()
    };
    let recorder = Recorder::new();
    let test = context("test-trace", "test-span");
    let story = Story::new(accounts_with(|model| model.saga(echo)))
        .telemetry(recorder.clone())
        .continuing(test.clone());
    DynScenario::new()
        .start("Echo", "run-1", balance())
        .then(&StreamRef::aggregate("Account", "a-1"), [deposited(7)])
        .saga("Echo", "run-1", SagaStatus::Completed(balance()))
        .outcome(&story)
        .expect("the story passes");

    // Its flow is named after its key, and it was started in the test's span;
    // the runtime opened no span for it.
    let cause = RunCause {
        correlation_id: "run-1".into(),
        trace: Some(test),
    };
    assert_eq!(*told.borrow(), [(Some(cause), None)]);
    assert_eq!(recorder.named("Domain.saga Echo"), Vec::new());
    assert!(
        recorder
            .counters()
            .iter()
            .all(|(counter, _, _)| *counter != Counter::Runs)
    );
    // What it sends continues the span it opened, and keeps its flow.
    let send = one(&recorder, "Domain.send Account.Deposit");
    assert_eq!(parent(&send), Some(&run_span));
    assert_eq!(
        text(&send, DomainAttribute::CorrelationId).as_deref(),
        Some("run-1")
    );
    all_ended_well(&recorder);
}

#[test]
fn an_adapter_that_observes_its_calls_runs_in_the_callers_span() {
    let score = OperationRef::new("Scorer", "score");
    // Scores each deposit to a-1.
    let scoring: PolicyHandler = {
        let score = score.clone();
        Rc::new(move |_, cx, trigger| {
            let score = score.clone();
            Box::pin(async move {
                if trigger.source.key() == "a-1" {
                    drop(cx.call_op(&score, trigger.event.clone()).await);
                }
            })
        })
    };
    let model = accounts_with(|model| {
        model
            .operation(OperationSpec::new("Scorer", "score"))
            .policy(
                PolicySpec::new("Scoring", move |_| Ok(scoring.clone())).source(
                    PolicySourceSpec::new(Origin::Aggregate(Name::from("Account"))),
                ),
            )
    });
    let given: Rc<RefCell<Vec<Option<SpanContext>>>> = Rc::default();
    let adapter = {
        let given = given.clone();
        move |_: Val, span: Option<SpanContext>| {
            given.borrow_mut().push(span);
            async { Ok(Exit::Success(balance())) }
        }
    };
    let recorder = Recorder::new();
    let story = Story::new(model)
        .telemetry(recorder.clone())
        .adapt_operation(&score, OperationAdapter::observing(adapter));
    DynScenario::new()
        .when(deposit("a-1", 5))
        .then(&StreamRef::aggregate("Account", "a-1"), [deposited(5)])
        .call(&score, |_| true)
        .returned(&score, balance())
        .outcome(&story)
        .expect("the story passes");

    // The adapter ran in the policy's span, and the runtime recorded no
    // span and no count of the call.
    let policy = one(&recorder, "Domain.policy Scoring");
    assert_eq!(*given.borrow(), [Some(policy.context)]);
    assert_eq!(recorder.named("Domain.external Scorer.score"), Vec::new());
    assert!(
        recorder
            .counters()
            .iter()
            .all(|(counter, _, _)| *counter != Counter::ExternalCalls)
    );
    all_ended_well(&recorder);
}
