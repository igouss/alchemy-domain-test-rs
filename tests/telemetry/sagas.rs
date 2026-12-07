//! Saga runs: each starts a trace of its own, linked to what started it, in
//! the flow of what started it; what its steps send keeps that flow.

use super::*;
use alchemy_domain_test::telemetry::{Counter, SpanKind};

#[story]
fn transfer(amount: i64) -> RequestTransfer {
    RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: amount.into() }
}
#[story]
fn requested(amount: i64) -> TransferEvent {
    TransferEvent::TransferRequested { from: "a-1", to: "a-2", amount: amount.into() }
}

/// Upstream: Telemetry.test.ts "a saga run starts its own trace, linked to the policy that started it"
#[test]
#[story]
fn a_saga_run_starts_its_own_trace_linked_to_the_policy_that_started_it() {
    let (story, recorder) = traced();
    Story::new()
        .given(
            &Account::at("a-1"),
            [opened("sam"), AccountEvent::MoneyDeposited { amount: 500, balance_after: 500 }],
        )
        .when(transfer(200))
        .then(
            &Account::at("a-1"),
            [AccountEvent::MoneyWithdrawn { amount: 200, balance_after: 300 }],
        )
        .then(
            &Account::at("a-2"),
            [AccountEvent::MoneyDeposited { amount: 200, balance_after: 200 }],
        )
        .then(&Transfer::at("t-1"), [requested(200), TransferEvent::TransferCompleted])
        .saga(ExecuteTransfer, "t-1", SagaStatus::Completed(()))
        .check_on(&story);

    let request = one(&recorder, "Domain.decide Transfer.RequestTransfer");
    let policy = one(&recorder, "Domain.policy TransferExecution");
    let run = one(&recorder, "Domain.saga ExecuteTransfer");
    assert_eq!(parent(&policy), Some(&request.context));
    assert_eq!((run.kind, parent(&run)), (SpanKind::Consumer, None));
    assert_ne!(run.context.trace_id, request.context.trace_id);
    assert_eq!(linked(&run), [&policy.context]);
    assert_eq!(run.links[0].attributes, Vec::new());
    assert_eq!(
        run.attributes,
        vec![
            (DomainAttribute::Saga.into(), "ExecuteTransfer".into()),
            (DomainAttribute::Key.into(), "t-1".into()),
            (DomainAttribute::CorrelationId.into(), "story:2".into()),
        ]
    );
    // The commands its steps send continue its trace and keep the flow.
    for name in [
        "Domain.send Account.WithdrawMoney",
        "Domain.send Account.DepositMoney",
        "Domain.send Transfer.SettleTransfer",
    ] {
        let send = one(&recorder, name);
        assert_eq!(parent(&send), Some(&run.context), "{name}");
        assert_eq!(text(&send, DomainAttribute::CorrelationId).as_deref(), Some("story:2"));
    }
    let settle = one(&recorder, "Domain.decide Transfer.SettleTransfer");
    assert_eq!(text(&settle, DomainAttribute::CorrelationId).as_deref(), Some("story:2"));
    let completed = [
        (DomainAttribute::Kind, "saga"),
        (DomainAttribute::Consumer, "ExecuteTransfer"),
        (DomainAttribute::Outcome, "ok"),
    ];
    assert_eq!(recorder.counter(Counter::Runs, &completed), 1);
    all_ended_well(&recorder);
}

#[test]
#[story]
fn a_saga_run_a_story_starts_is_its_own_flow() {
    let (story, recorder) = traced();
    Story::new()
        .given(
            &Account::at("a-1"),
            [AccountEvent::MoneyDeposited { amount: 50, balance_after: 50 }],
        )
        .start(ExecuteTransfer, "t-9", TransferInput { from: "a-1", to: "a-2", amount: 20 })
        .then(&Account::at("a-1"), [AccountEvent::MoneyWithdrawn { amount: 20, balance_after: 30 }])
        .then(&Account::at("a-2"), [AccountEvent::MoneyDeposited { amount: 20, balance_after: 20 }])
        .then_nothing(&Transfer::at("t-9"))
        .saga(ExecuteTransfer, "t-9", SagaStatus::Completed(()))
        .check_on(&story);

    // Started from outside the model: nothing to link to, and the flow is
    // named after the run's key (upstream's `cause?.correlationId ?? executionId`).
    let run = one(&recorder, "Domain.saga ExecuteTransfer");
    assert_eq!((parent(&run), linked(&run).len()), (None, 0));
    assert_eq!(text(&run, DomainAttribute::CorrelationId).as_deref(), Some("t-9"));
    let withdrawal = one(&recorder, "Domain.decide Account.WithdrawMoney");
    assert_eq!(text(&withdrawal, DomainAttribute::CorrelationId).as_deref(), Some("t-9"));
    all_ended_well(&recorder);
}

#[test]
#[story]
fn a_refused_run_counts_its_rejection() {
    let (story, recorder) = traced();
    Story::new()
        .given(
            &Account::at("a-1"),
            [AccountEvent::MoneyDeposited { amount: 9000, balance_after: 9000 }],
        )
        .when(transfer(6000))
        .then(&Transfer::at("t-1"), [requested(6000)])
        .clock("2026-01-02T00:00:00Z")
        .then(&Transfer::at("t-1"), [TransferEvent::TransferFailed { reason: "not approved" }])
        .saga(ExecuteTransfer, "t-1", SagaStatus::Rejected(TransferRefused::NotApproved))
        .check_on(&story);

    let run = one(&recorder, "Domain.saga ExecuteTransfer");
    assert_eq!(exit(&run), &SpanExit::Failure("NotApproved"));
    let refused = [
        (DomainAttribute::Kind, "saga"),
        (DomainAttribute::Consumer, "ExecuteTransfer"),
        (DomainAttribute::Outcome, "NotApproved"),
    ];
    assert_eq!(recorder.counter(Counter::Runs, &refused), 1);
}

#[test]
#[story]
fn a_run_still_waiting_when_the_story_ends_ends_interrupted() {
    let (story, recorder) = traced();
    Story::new()
        .given(
            &Account::at("a-1"),
            [AccountEvent::MoneyDeposited { amount: 9000, balance_after: 9000 }],
        )
        .when(transfer(6000))
        .then(&Transfer::at("t-1"), [requested(6000)])
        .saga(ExecuteTransfer, "t-1", SagaStatus::Running)
        .check_on(&story);

    // Every span ends: the run waiting for its approval, as interrupted.
    let run = one(&recorder, "Domain.saga ExecuteTransfer");
    assert_eq!(exit(&run), &SpanExit::Interrupted);
    for span in recorder.spans() {
        assert!(span.ended(), "{} is still open", span.name);
    }
}
