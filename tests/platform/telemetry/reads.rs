//! Reads: a view's or a stream's validator judges each client's read in a
//! span of its own, `Domain.validate`, which says what is read and how
//! (upstream's Model.ts); a read nothing guards has none.

use super::*;
use alchemy_domain_test::host::{Caller, Host, block_on};
use alchemy_domain_test::telemetry::{SpanId, SpanKind, TraceId};
use alchemy_domain_test::{Aggregate, Story, story};

/// Upstream: Api.test.ts "validate reads a service its Layer resolved, traced as Domain.validate"
/// (its span), on the bank's `AccountSummary`
#[test]
#[story]
fn a_validator_judges_each_read_in_a_span_that_continues_the_read() {
    let (story, recorder) = traced();
    let test = SpanContext {
        trace_id: TraceId::new("test-trace"),
        span_id: SpanId::new("test-span"),
        sampled: true,
    };
    let summary = Summary {
        customer_id: Some(String::from("sam")),
        owner: Some(String::from("sam")),
        balance: 0,
        movements: 0,
        frozen: false,
        closed: false,
    };
    Story::new()
        .given(Account::at("a-1"), [opened_by("sam")])
        .provide(CurrentActor::Customer("sam"))
        .read(AccountSummary, "a-1", summary)
        .provide(CurrentActor::Customer("kim"))
        .read_rejected(AccountSummary, "a-1")
        .rejected(NotOwner)
        .check_on(&story.continuing(test.clone()));

    let judged = recorder.named(SpanName::validate::<AccountSummary>());
    let exits: Vec<&SpanExit> = judged.iter().map(exit).collect();
    assert_eq!(exits, [&SpanExit::Success, &SpanExit::Failure("NotOwner".to_string())]);
    for span in &judged {
        assert_eq!((span.kind, parent(span)), (SpanKind::Internal, Some(&test)));
        assert_eq!(text(span, DomainAttribute::Read).as_deref(), Some("AccountSummary"));
        assert_eq!(text(span, DomainAttribute::Mode).as_deref(), Some("get"));
    }
}

#[test]
#[story]
fn a_list_of_a_stream_is_judged_in_the_mode_list_and_an_unguarded_read_is_not_traced() {
    let recorder = Recorder::new();
    let host = Host::builder(bank().unwrap())
        .provide(CurrentActor::Customer("sam"))
        .telemetry(recorder.clone())
        .build()
        .unwrap();
    host.send(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }).unwrap();
    host.send(DepositMoney { account_id: "a-1", amount: 40 }).unwrap();
    block_on(host.settle()).unwrap();
    let sam = Caller::new().provide(CurrentActor::Customer("sam"));
    assert_eq!(host.entries_as(AccountCard, "a-1", &sam).unwrap().len(), 1);
    assert_eq!(host.view_as(LargeMovements, "a-1", &sam).unwrap(), Some(Movements { large: 0 }));

    let listed = one(&recorder, "Domain.validate AccountCard");
    assert_eq!(text(&listed, DomainAttribute::Read).as_deref(), Some("AccountCard"));
    assert_eq!(text(&listed, DomainAttribute::Mode).as_deref(), Some("list"));
    assert_eq!(recorder.named(SpanName::validate::<LargeMovements>()), []);
    all_ended_well(&recorder);
}

#[test]
#[story]
fn a_callers_read_continues_the_span_it_is_made_in_else_is_a_root() {
    let recorder = Recorder::new();
    let host = Host::builder(bank().unwrap())
        .provide(CurrentActor::Customer("sam"))
        .telemetry(recorder.clone())
        .build()
        .unwrap();
    host.send(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }).unwrap();
    block_on(host.settle()).unwrap();
    let request = SpanContext {
        trace_id: TraceId::new("request-trace"),
        span_id: SpanId::new("request-span"),
        sampled: true,
    };
    let in_request = Caller::new().provide(CurrentActor::Customer("sam")).within(request.clone());
    let sam = Caller::new().provide(CurrentActor::Customer("sam"));
    host.entries_as(AccountCard, "a-1", &in_request).unwrap();
    host.entries_as(AccountCard, "a-1", &sam).unwrap();

    let judged = recorder.named(SpanName::validate::<AccountCard>());
    let parents: Vec<Option<&SpanContext>> = judged.iter().map(parent).collect();
    assert_eq!(parents, [Some(&request), None]);
}
