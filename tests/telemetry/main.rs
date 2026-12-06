//! Telemetry: upstream's Telemetry.test.ts stories, and its query telemetry
//! from Query.test.ts, told about the bank with a `Recorder` attached. Each
//! pins the names, parents, links, attributes and metrics upstream records,
//! and that every span ended.

mod decisions;
mod defects;
mod dynamic;
mod flows;
mod observing;
mod projections;
mod queries;
mod revisions;
mod runs;
mod sagas;
mod schedules;

use alchemy_domain_test::prelude::*;
use alchemy_domain_test::telemetry::{
    AttributeValue, DomainAttribute, RecordedSpan, Recorder, SpanContext, SpanExit, SpanStatus,
};
use bank_domain::*;

/// The bank, scoring stubbed, recording into a fresh recorder.
fn traced() -> (Story, Recorder) {
    let recorder = Recorder::new();
    let story = Story::new(bank())
        .stub::<Score>()
        .telemetry(recorder.clone());
    (story, recorder)
}

fn opened(owner: &str) -> AccountEvent {
    AccountEvent::AccountOpened {
        owner: owner.into(),
        tax_id: Redacted::new(format!("tax-{owner}").into()),
    }
}
fn deposited(amount: i64, balance_after: i64) -> AccountEvent {
    AccountEvent::MoneyDeposited {
        amount: amount.into(),
        balance_after: balance_after.into(),
    }
}
fn withdrawn(amount: i64, balance_after: i64) -> AccountEvent {
    AccountEvent::MoneyWithdrawn {
        amount: amount.into(),
        balance_after: balance_after.into(),
    }
}
fn withdraw(account: &str, amount: i64) -> WithdrawMoney {
    WithdrawMoney {
        account_id: account.into(),
        amount: amount.into(),
    }
}
fn deposit(account: &str, amount: i64) -> DepositMoney {
    DepositMoney {
        account_id: account.into(),
        amount: amount.into(),
    }
}

/// The one span of a name, or the test fails saying what was recorded.
fn one(recorder: &Recorder, name: &str) -> RecordedSpan {
    recorder
        .one(name)
        .unwrap_or_else(|not_one| panic!("{not_one}"))
}

/// The span a span continues.
fn parent(span: &RecordedSpan) -> Option<&SpanContext> {
    span.parent.as_ref()
}

/// The spans a span links to.
fn linked(span: &RecordedSpan) -> Vec<&SpanContext> {
    span.links.iter().map(|link| &link.context).collect()
}

/// A string attribute.
fn text(span: &RecordedSpan, key: DomainAttribute) -> Option<String> {
    match span.attribute(key) {
        Some(AttributeValue::String(text)) => Some(text.clone()),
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
