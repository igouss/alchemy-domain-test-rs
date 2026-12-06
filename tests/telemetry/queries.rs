//! Queries: a span per answer, with the rows a page holds, the outcome and
//! what the handler annotates; and a count by outcome.

use super::*;
use alchemy_domain_test::message::Matches;
use alchemy_domain_test::query::PageOptions;
use alchemy_domain_test::telemetry::{AttributeKey, Counter, SpanId, SpanKind, SpanName, TraceId};

fn sam() -> ForAccount {
    ForAccount {
        account: "sam-1".into(),
    }
}

/// Any row.
#[derive(Debug)]
struct Row;
impl Matches<LedgerRow> for Row {
    fn matches(&self, _: &LedgerRow) -> bool {
        true
    }
}

/// Sam's account, opened, with a deposit of 500 and one of 5.
fn deposits(
    story: &Story,
) -> alchemy_domain_test::story::Scenario<alchemy_domain_test::story::After<DepositMoney>> {
    let account = Account::at("sam-1");
    story
        .scenario()
        .given(&account, [opened("sam")])
        .when(deposit("sam-1", 500))
        .then(&account, [deposited(500, 500)])
        .when(deposit("sam-1", 5))
        .then(&account, [deposited(5, 505)])
}

#[test]
fn a_story_run_in_a_span_continues_it_in_what_its_steps_start() {
    let (story, recorder) = traced();
    let test = SpanContext {
        trace_id: TraceId::new("test-trace"),
        span_id: SpanId::new("test-span"),
        sampled: true,
    };
    deposits(&story.continuing(test.clone()))
        .provide(CurrentActor::Customer("sam".into()))
        .query_rows::<AccountMovements>(sam(), PageOptions::new().take(1), [Row])
        .check();

    // Each command's send and the query continue the test's span; what
    // they cause continues them.
    let sends = recorder.named("Domain.send Account.DepositMoney");
    let query = one(&recorder, "Domain.query AccountMovements");
    assert_eq!(sends.len(), 2);
    for span in sends.iter().chain([&query]) {
        assert_eq!(parent(span), Some(&test), "{}", span.name);
    }
    // A projection batch starts a trace of its own, linked to its inputs.
    for span in recorder.spans() {
        let own_trace = matches!(span.name, SpanName::Projection(_));
        assert_eq!(
            span.context.trace_id == test.trace_id,
            !own_trace,
            "{}",
            span.name
        );
    }
    all_ended_well(&recorder);
}

#[test]
fn a_handler_scopes_a_cross_key_result_to_what_the_caller_may_see() {
    let (story, recorder) = traced();
    deposits(&story)
        .provide(CurrentActor::Customer("sam".into()))
        .query_rows::<AccountMovements>(sam(), PageOptions::new().take(1), [Row])
        .check();

    let span = one(&recorder, "Domain.query AccountMovements");
    assert_eq!(
        (span.kind, parent(&span), linked(&span).len()),
        (SpanKind::Internal, None, 0)
    );
    assert_eq!(
        span.attribute(DomainAttribute::Query),
        Some(&"AccountMovements".into())
    );
    assert_eq!(
        span.attribute(DomainAttribute::QueryRows),
        Some(&1_i64.into())
    );
    assert_eq!(span.attribute(DomainAttribute::Outcome), Some(&"ok".into()));
    // Only what the handler annotates is recorded: the page size, not the account.
    assert_eq!(span.attribute("query.take"), Some(&1_i64.into()));
    let annotated: Vec<&AttributeKey> = span
        .attributes
        .iter()
        .map(|(key, _)| key)
        .filter(|key| matches!(key, AttributeKey::Annotation(_)))
        .collect();
    assert_eq!(annotated, [&AttributeKey::from("query.take")]);
    assert!(
        span.attributes
            .iter()
            .all(|(_, value)| !value.to_string().contains("sam"))
    );
    all_ended_well(&recorder);
}

#[test]
fn counts_queries_by_outcome() {
    let (story, recorder) = traced();
    deposits(&story)
        .provide(CurrentActor::Customer("kim".into()))
        .query_rejected::<AccountMovements>(sam())
        .rejected(NotYourAccount {
            account: "sam-1".into(),
        })
        .check();

    let refused = [
        (DomainAttribute::Query, "AccountMovements"),
        (DomainAttribute::Outcome, "NotYourAccount"),
    ];
    assert_eq!(recorder.counter(Counter::Queries, &refused), 1);
    let span = one(&recorder, "Domain.query AccountMovements");
    assert_eq!(
        span.attribute(DomainAttribute::Outcome),
        Some(&"NotYourAccount".into())
    );
    // A refusal has no page.
    assert_eq!(span.attribute(DomainAttribute::QueryRows), None);
    assert!(matches!(
        &span.status,
        alchemy_domain_test::telemetry::SpanStatus::Ended {
            exit: SpanExit::Failure(_),
            ..
        }
    ));
}
