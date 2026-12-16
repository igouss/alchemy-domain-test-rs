//! Saga runs: each starts a trace of its own, linked to what started it, in
//! the flow of what started it; what its steps send keeps that flow.

use super::*;
use alchemy_domain_test::host::{Host, block_on};
use alchemy_domain_test::saga::SagaStatus;
use alchemy_domain_test::story::WhiteBox;
use alchemy_domain_test::telemetry::{Counter, SpanId, SpanKind, TraceId};
use alchemy_domain_test::{Aggregate, Story, story};

#[story]
fn transfer(amount: u32) -> RequestTransfer {
    RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: Cents::new(amount) }
}
/// A transfer the bank's own code requested: one over the approval
/// threshold waits for an approval.
#[story]
fn requested(amount: u32) -> TransferEvent {
    let amount = Cents::new(amount);
    TransferEvent::Requested {
        from: "a-1",
        to: "a-2",
        amount,
        requested_by: CurrentActor::System("bank"),
        needs_approval: amount > APPROVAL_THRESHOLD,
    }
}

/// Sam's account with a balance, and kim's, empty.
#[story]
fn accounts(balance: u32) -> Story<WhiteBox, (), CurrentActor> {
    let amount = Cents::new(balance);
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(
            &Account::at("a-1"),
            [
                opened_by("sam"),
                AccountEvent::MoneyDeposited { amount, balance_after: amount.get() },
            ],
        )
        .given(&Account::at("a-2"), [opened_by("kim")])
}

/// Upstream: Telemetry.test.ts.
#[test]
#[story]
fn a_saga_run_starts_its_own_trace_linked_to_the_policy_that_started_it() {
    let (story, recorder) = traced();
    accounts(500)
        .when(transfer(200))
        .then(
            &Account::at("a-1"),
            [AccountEvent::TransferDebited { transfer_id: "t-1", amount: 200, balance_after: 300 }],
        )
        .then(
            &Account::at("a-2"),
            [AccountEvent::TransferCredited {
                transfer_id: "t-1",
                amount: 200,
                balance_after: 200,
            }],
        )
        .then(&Transfer::at("t-1"), [requested(200), TransferEvent::Completed])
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
            (DomainAttribute::CorrelationId.into(), "story:4".into()),
        ]
    );
    // The commands its steps send continue its trace and keep the flow.
    for name in [
        "Domain.send Account.DebitTransfer",
        "Domain.send Account.CreditTransfer",
        "Domain.send Transfer.CompleteTransfer",
    ] {
        let send = one(&recorder, name);
        assert_eq!(parent(&send), Some(&run.context), "{name}");
        assert_eq!(text(&send, DomainAttribute::CorrelationId).as_deref(), Some("story:4"));
    }
    let complete = one(&recorder, "Domain.decide Transfer.CompleteTransfer");
    assert_eq!(text(&complete, DomainAttribute::CorrelationId).as_deref(), Some("story:4"));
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
    let input = TransferInput {
        from: "a-1",
        to: "a-2",
        amount: 20,
        requested_by: CurrentActor::Customer("sam"),
        needs_approval: false,
    };
    accounts(50)
        .start(ExecuteTransfer, "t-9", input)
        .then(
            &Account::at("a-1"),
            [AccountEvent::TransferDebited { transfer_id: "t-9", amount: 20, balance_after: 30 }],
        )
        .then(
            &Account::at("a-2"),
            [AccountEvent::TransferCredited { transfer_id: "t-9", amount: 20, balance_after: 20 }],
        )
        .then_nothing(&Transfer::at("t-9"))
        .saga(ExecuteTransfer, "t-9", SagaStatus::Completed(()))
        .check_on(&story);

    // Started from outside the model: nothing to link to, and the flow is
    // named after the run's key (upstream's `cause?.correlationId ?? executionId`).
    let run = one(&recorder, "Domain.saga ExecuteTransfer");
    assert_eq!((parent(&run), linked(&run).len()), (None, 0));
    assert_eq!(text(&run, DomainAttribute::CorrelationId).as_deref(), Some("t-9"));
    let debit = one(&recorder, "Domain.decide Account.DebitTransfer");
    assert_eq!(text(&debit, DomainAttribute::CorrelationId).as_deref(), Some("t-9"));
    all_ended_well(&recorder);
}

#[test]
#[story]
fn a_refused_run_counts_its_rejection() {
    let (story, recorder) = traced();
    let short = DebitRejection::InsufficientFunds { balance: 100, requested: 600 };
    accounts(100)
        .when(transfer(600))
        .then(
            &Transfer::at("t-1"),
            [requested(600), TransferEvent::Failed { reason: "insufficient funds" }],
        )
        .saga(ExecuteTransfer, "t-1", SagaStatus::Rejected(TransferRefused::Debit(short)))
        .check_on(&story);

    let run = one(&recorder, "Domain.saga ExecuteTransfer");
    assert_eq!(
        exit(&run),
        &SpanExit::Failure(
            "TransferRefused::Debit(DebitRejection::InsufficientFunds { balance: 100, requested: 600 })"
        )
    );
    let refused = [
        (DomainAttribute::Kind, "saga"),
        (DomainAttribute::Consumer, "ExecuteTransfer"),
        (DomainAttribute::Outcome, "Debit"),
    ];
    assert_eq!(recorder.counter(Counter::Runs, &refused), 1);
}

#[test]
#[story]
fn a_run_still_waiting_when_the_story_ends_ends_interrupted() {
    let (story, recorder) = traced();
    accounts(30_000)
        .when(transfer(20_000))
        .then(&Transfer::at("t-1"), [requested(20_000)])
        .saga(ExecuteTransfer, "t-1", SagaStatus::Running)
        .check_on(&story);

    // Every span ends: the run waiting for its approval, as interrupted.
    let run = one(&recorder, "Domain.saga ExecuteTransfer");
    assert_eq!(exit(&run), &SpanExit::Interrupted);
    for span in recorder.spans() {
        assert!(span.ended(), "{} is still open", span.name);
    }
    // The run did not end, so it is not counted.
    let saga_runs = recorder.counters().into_iter().filter(|(counter, attributes, _)| {
        *counter == Counter::Runs
            && attributes.contains(&(DomainAttribute::Kind, std::borrow::Cow::Borrowed("saga")))
    });
    assert_eq!(saga_runs.count(), 0);
}

#[test]
#[story]
fn a_saga_run_a_story_starts_in_a_span_links_to_it() {
    let (story, recorder) = traced();
    let test = SpanContext {
        trace_id: TraceId::new("test-trace"),
        span_id: SpanId::new("test-span"),
        sampled: true,
    };
    let input = TransferInput {
        from: "a-1",
        to: "a-2",
        amount: 20,
        requested_by: CurrentActor::Customer("sam"),
        needs_approval: false,
    };
    accounts(50)
        .start(ExecuteTransfer, "t-9", input)
        .then(
            &Account::at("a-1"),
            [AccountEvent::TransferDebited { transfer_id: "t-9", amount: 20, balance_after: 30 }],
        )
        .then(
            &Account::at("a-2"),
            [AccountEvent::TransferCredited { transfer_id: "t-9", amount: 20, balance_after: 20 }],
        )
        .then_nothing(&Transfer::at("t-9"))
        .saga(ExecuteTransfer, "t-9", SagaStatus::Completed(()))
        .check_on(&story.continuing(test.clone()));

    let run = one(&recorder, "Domain.saga ExecuteTransfer");
    assert_eq!((parent(&run), linked(&run)), (None, vec![&test]));
    assert_ne!(run.context.trace_id, test.trace_id);
    all_ended_well(&recorder);
}

/// A saga run a host starts within a span links to it, its trace its own.
#[test]
#[story]
fn a_saga_run_a_host_starts_within_a_span_links_to_it() {
    let recorder = Recorder::new();
    let host = Host::builder(bank().unwrap())
        .adapter::<Score, _, _>(|_| async { Ok(Scored { risk: 0.0 }) })
        .telemetry(recorder.clone())
        .build()
        .expect("a host");
    let request = SpanContext {
        trace_id: TraceId::new("request-trace"),
        span_id: SpanId::new("request-span"),
        sampled: true,
    };
    let input = TransferInput {
        from: "a-1",
        to: "a-2",
        amount: 20,
        requested_by: CurrentActor::Customer("sam"),
        needs_approval: false,
    };
    host.start_within(ExecuteTransfer, "t-9", input, &request).expect("the bank runs transfers");
    block_on(host.settle()).expect("the host settles");
    let run = one(&recorder, "Domain.saga ExecuteTransfer");
    assert_eq!((parent(&run), linked(&run)), (None, vec![&request]));
    assert_ne!(run.context.trace_id, request.trace_id);
}
