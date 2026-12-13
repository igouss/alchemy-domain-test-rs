//! Views and projections: a view's fold continues the commit's trace; a
//! projection batch starts a trace of its own, linked to each commit it handles.

use super::*;
use alchemy_domain_test::host::Host;
use alchemy_domain_test::telemetry::{Counter, Histogram, Link, SpanKind};
use alchemy_domain_test::{Aggregate, Story, story};

/// A deposit on Sam's opened account: a view folds it, the ledger projects it.
#[story]
fn deposited_story() -> Recorder {
    let (story, recorder) = traced();
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(
            &Account::at("a-1"),
            [opened_by("sam"), AccountEvent::MoneyDeposited { amount: 10, balance_after: 10 }],
        )
        .when(DepositMoney { account_id: "a-1", amount: 30 })
        .then(&Account::at("a-1"), [AccountEvent::MoneyDeposited { amount: 30, balance_after: 40 }])
        .check_on(&story);
    recorder
}

/// The ledger's batch for the story's deposit.
fn ledger_batch(recorder: &Recorder) -> RecordedSpan {
    let mut batches: Vec<_> = recorder
        .named("Domain.projection Ledger")
        .into_iter()
        .filter(|batch| text(batch, DomainAttribute::CorrelationId).as_deref() == Some("story:3"))
        .collect();
    assert_eq!(batches.len(), 1, "{batches:?}");
    batches.remove(0)
}

/// Upstream: Telemetry.test.ts "a projection batch links to the commits it handles"
#[test]
#[story]
fn a_projection_batch_links_to_the_commits_it_handles() {
    let recorder = deposited_story();
    let deposit = one(&recorder, "Domain.decide Account.DepositMoney");
    let batch = ledger_batch(&recorder);

    assert_eq!((batch.kind, parent(&batch)), (SpanKind::Consumer, None));
    assert_ne!(batch.context.trace_id, deposit.context.trace_id);
    assert_eq!(
        batch.links,
        vec![Link {
            context: deposit.context.clone(),
            attributes: vec![
                (DomainAttribute::CorrelationId.into(), "story:3"),
                (DomainAttribute::Stream.into(), "Account/a-1"),
                (DomainAttribute::Seq.into(), 3_i64.into()),
            ],
        }]
    );
    assert_eq!(batch.attribute(DomainAttribute::Batch), Some(&1));
    assert_eq!(batch.attribute(DomainAttribute::Key), Some(&"a-1"));
    let ledger = [(DomainAttribute::Kind, "projection"), (DomainAttribute::Consumer, "Ledger")];
    // The given's batch and the deposit's, each of one input, at once.
    assert_eq!(recorder.histogram(Histogram::Lag, &ledger), [0, 0]);
    assert_eq!(
        recorder
            .histogram(Histogram::ProjectionBatchSize, &[(DomainAttribute::Consumer, "Ledger")]),
        [1, 1]
    );
    let ran = [ledger[0], ledger[1], (DomainAttribute::Outcome, "ok")];
    assert_eq!(recorder.counter(Counter::Runs, &ran), 2);
    all_ended_well(&recorder);
}

/// Upstream: Telemetry.test.ts "a single-flow batch keeps its correlation id and lists it"
#[test]
#[story]
fn a_single_flow_batch_keeps_its_correlation_id_and_lists_it() {
    let recorder = deposited_story();
    let batch = ledger_batch(&recorder);
    assert_eq!(text(&batch, DomainAttribute::CorrelationId).as_deref(), Some("story:3"));
    assert_eq!(
        batch.attribute(DomainAttribute::CorrelationIds),
        Some(&vec!["story:3".to_string()].into())
    );
}

#[test]
#[story]
fn history_is_projected_in_a_trace_of_its_own() {
    let recorder = deposited_story();
    let history: Vec<_> = recorder
        .named("Domain.projection AccountCards")
        .into_iter()
        .filter(|batch| text(batch, DomainAttribute::CorrelationId).as_deref() == Some("given"))
        .collect();
    let [given] = history.as_slice() else {
        panic!("one batch of the given deposit: {history:?}");
    };
    // History was decided in no span: nothing to link to.
    assert_eq!((parent(given), linked(given).len()), (None, 0));
    assert_eq!(given.attribute(DomainAttribute::Batch), Some(&1));
}

#[test]
fn a_view_fold_continues_the_commits_trace() {
    let recorder = deposited_story();
    let deposit = one(&recorder, "Domain.decide Account.DepositMoney");
    // History is folded untraced: the one fold is the deposit's.
    let fold = one(&recorder, "Domain.view AccountSummary");
    assert_eq!((fold.kind, parent(&fold)), (SpanKind::Consumer, Some(&deposit.context)));
    assert_eq!(
        fold.attributes,
        vec![
            (DomainAttribute::View.into(), "AccountSummary".into()),
            (DomainAttribute::Key.into(), "a-1".into()),
            (DomainAttribute::Batch.into(), 1_i64.into()),
            (DomainAttribute::Source.into(), "Account/a-1".into()),
            (DomainAttribute::Seq.into(), 3_i64.into()),
            (DomainAttribute::Event.into(), "MoneyDeposited".into()),
            (DomainAttribute::CommandId.into(), "story:3".into()),
            (DomainAttribute::CorrelationId.into(), "story:3".into()),
        ]
    );
    let folded = [
        (DomainAttribute::Kind, "view"),
        (DomainAttribute::Consumer, "AccountSummary"),
        (DomainAttribute::Outcome, "ok"),
    ];
    assert_eq!(recorder.counter(Counter::Runs, &folded), 1);
}

// Upstream's `telemetry: { views: false }` as a model is hosted (Telemetry.ts,
// Kernel.ts `observe`): a view's fold is the busiest span, and a host may
// leave it out; everything else is traced as before.
#[test]
#[story]
fn a_host_may_leave_out_the_view_folds() {
    let folds = |traced: bool| {
        let recorder = Recorder::new();
        let host = Host::builder(bank().unwrap())
            .provide(CurrentActor::Customer("sam".into()))
            .telemetry(recorder.clone())
            .trace_views(traced)
            .build()
            .expect("a host");
        let open = OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" };
        host.send(open).expect("an account");
        host.send(DepositMoney { account_id: "a-1", amount: 5 }).expect("a deposit");
        let decided = recorder.named("Domain.decide Account.DepositMoney").len();
        (decided, recorder.named("Domain.view AccountSummary").len())
    };
    // The view folds the opening and the deposit.
    assert_eq!(folds(true), (1, 2));
    assert_eq!(folds(false), (1, 0));
}
