//! Queries: a span per answer, with the rows a page holds, the outcome and
//! what the handler annotates; and a count by outcome.

use super::*;
use alchemy_domain_test::message::Matches;
use alchemy_domain_test::query::PageOptions;
use alchemy_domain_test::story::{After, WhiteBox};
use alchemy_domain_test::telemetry::{AttributeKey, Counter, SpanId, SpanKind, SpanName, TraceId};
use alchemy_domain_test::{Aggregate, Story, story};

#[story]
fn sam() -> ForAccount {
    ForAccount { account: "sam-1" }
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
#[story]
fn deposits() -> Story<WhiteBox, After<DepositMoney>, CurrentActor> {
    let account = Account::at("sam-1");
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(&account, [opened_by("sam")])
        .when(DepositMoney { account_id: "sam-1", amount: 500 })
        .then(&account, [AccountEvent::MoneyDeposited { amount: 500, balance_after: 500 }])
        .when(DepositMoney { account_id: "sam-1", amount: 5 })
        .then(&account, [AccountEvent::MoneyDeposited { amount: 5, balance_after: 505 }])
}

#[test]
#[story]
fn a_story_run_in_a_span_continues_it_in_what_its_steps_start() {
    let (story, recorder) = traced();
    let test = SpanContext {
        trace_id: TraceId::new("test-trace"),
        span_id: SpanId::new("test-span"),
        sampled: true,
    };
    deposits()
        .provide(CurrentActor::Customer("sam"))
        .query_rows(AccountMovements, sam(), PageOptions::new().take(1), [Row])
        .check_on(&story.continuing(test.clone()));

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
        assert_eq!(span.context.trace_id == test.trace_id, !own_trace, "{}", span.name);
    }
    all_ended_well(&recorder);
}

/// Upstream: Query.test.ts "a handler scopes a cross-key result to what the caller may see" (its span)
#[test]
#[story]
fn a_query_span_records_only_what_its_handler_annotates() {
    let (story, recorder) = traced();
    deposits()
        .provide(CurrentActor::Customer("sam"))
        .query_rows(AccountMovements, sam(), PageOptions::new().take(1), [Row])
        .check_on(&story);

    let span = one(&recorder, "Domain.query AccountMovements");
    assert_eq!((span.kind, parent(&span), linked(&span).len()), (SpanKind::Internal, None, 0));
    assert_eq!(span.attribute(DomainAttribute::Query), Some(&"AccountMovements"));
    assert_eq!(span.attribute(DomainAttribute::QueryRows), Some(&1));
    assert_eq!(span.attribute(DomainAttribute::Outcome), Some(&"ok"));
    // Only what the handler annotates is recorded: the page size, not the account.
    assert_eq!(span.attribute("query.take"), Some(&1));
    let annotated: Vec<&AttributeKey> = span
        .attributes
        .iter()
        .map(|(key, _)| key)
        .filter(|key| matches!(key, AttributeKey::Annotation(_)))
        .collect();
    assert_eq!(annotated, [&AttributeKey::from("query.take")]);
    assert!(span.attributes.iter().all(|(_, value)| !value.to_string().contains("sam")));
    all_ended_well(&recorder);
}

/// Upstream: Query.test.ts "counts queries by outcome"
#[test]
#[story]
fn counts_queries_by_outcome() {
    let (story, recorder) = traced();
    deposits()
        .provide(CurrentActor::Customer("kim"))
        .query_rejected(AccountMovements, sam())
        .rejected(NotYourAccount { account: "sam-1" })
        .check_on(&story);

    let refused = [
        (DomainAttribute::Query, "AccountMovements"),
        (DomainAttribute::Outcome, "NotYourAccount"),
    ];
    assert_eq!(recorder.counter(Counter::Queries, &refused), 1);
    let span = one(&recorder, "Domain.query AccountMovements");
    assert_eq!(span.attribute(DomainAttribute::Outcome), Some(&"NotYourAccount"));
    // A refusal has no page.
    assert_eq!(span.attribute(DomainAttribute::QueryRows), None);
    assert_eq!(exit(&span), &SpanExit::Failure("NotYourAccount { account: \"sam-1\" }"));
}
