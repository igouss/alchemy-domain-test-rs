//! Rewrites and compactions: a client span each, the compaction's archive
//! inside its own, and the roll-up committed as history, in no span.

use super::*;
use alchemy_domain_test::telemetry::{SpanId, SpanKind, TraceId};
use alchemy_domain_test::{Aggregate, Story, story};

#[test]
#[story]
fn a_rewrite_is_a_client_span_naming_its_run() {
    let (story, recorder) = traced();
    let sam = Account::at("sam-1");
    Story::new()
        .given(
            &sam,
            [opened_by("sam"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .rewrite(&sam, ForgetOwner { customer_id: "sam" })
        .check_on(&story);

    let rewrite = one(&recorder, "Domain.rewrite Account.ForgetOwner");
    assert_eq!((rewrite.kind, parent(&rewrite)), (SpanKind::Client, None));
    assert_eq!(
        rewrite.attributes,
        vec![
            (DomainAttribute::Aggregate.into(), "Account".into()),
            (DomainAttribute::Id.into(), "sam-1".into()),
            (DomainAttribute::RewriteId.into(), "story:2".into()),
        ]
    );
    all_ended_well(&recorder);
}

#[test]
#[story]
fn a_compaction_archives_in_a_span_of_its_own_and_commits_history() {
    let (story, recorder) = traced();
    let sam = Account::at("sam-1");
    Story::new()
        .given(
            &sam,
            [
                opened_by("sam"),
                AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 },
                AccountEvent::MoneyWithdrawn { amount: 30, balance_after: 70 },
            ],
        )
        .compact(&sam, BringForward)
        .then(
            &sam,
            [AccountEvent::BalanceBroughtForward {
                account: AccountState::Open(Open {
                    customer_id: "sam",
                    owner: "sam",
                    balance: 70,
                    frozen: None,
                    today: Today { day: "2026-01-01T00:00:00Z", withdrawn: 30 },
                }),
            }],
        )
        .check_on(&story);

    let compact = one(&recorder, "Domain.compact Account.BringForward");
    assert_eq!((compact.kind, parent(&compact)), (SpanKind::Client, None));
    assert_eq!(
        compact.attributes,
        vec![
            (DomainAttribute::Aggregate.into(), "Account".into()),
            (DomainAttribute::Id.into(), "sam-1".into()),
        ]
    );
    let archive = one(&recorder, "Domain.compaction BringForward");
    assert_eq!((archive.kind, parent(&archive)), (SpanKind::Internal, Some(&compact.context)));
    assert_eq!(
        archive.attributes,
        vec![
            (DomainAttribute::Aggregate.into(), "Account".into()),
            (DomainAttribute::Id.into(), "sam-1".into()),
            (DomainAttribute::Events.into(), 3_i64.into()),
        ]
    );
    // The roll-up is history, no command: nothing sends or decides it, and
    // no view folds it in a span.
    for span in recorder.spans() {
        let name = span.name.to_string();
        assert!(
            name.starts_with("Domain.projection ") || name.starts_with("Domain.compact"),
            "{name}"
        );
    }
    all_ended_well(&recorder);
}

#[test]
#[story]
fn a_rewrite_and_a_compaction_in_a_story_run_in_a_span_continue_it() {
    let test = SpanContext {
        trace_id: TraceId::new("test-trace"),
        span_id: SpanId::new("test-span"),
        sampled: true,
    };
    let sam = Account::at("sam-1");

    let (story, rewritten) = traced();
    Story::new()
        .given(
            &sam,
            [opened_by("sam"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .rewrite(&sam, ForgetOwner { customer_id: "sam" })
        .check_on(&story.continuing(test.clone()));
    assert_eq!(parent(&one(&rewritten, "Domain.rewrite Account.ForgetOwner")), Some(&test));

    let (story, compacted) = traced();
    Story::new()
        .given(
            &sam,
            [
                opened_by("sam"),
                AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 },
                AccountEvent::MoneyWithdrawn { amount: 30, balance_after: 70 },
            ],
        )
        .compact(&sam, BringForward)
        .then(
            &sam,
            [AccountEvent::BalanceBroughtForward {
                account: AccountState::Open(Open {
                    customer_id: "sam",
                    owner: "sam",
                    balance: 70,
                    frozen: None,
                    today: Today { day: "2026-01-01T00:00:00Z", withdrawn: 30 },
                }),
            }],
        )
        .check_on(&story.continuing(test.clone()));
    assert_eq!(parent(&one(&compacted, "Domain.compact Account.BringForward")), Some(&test));
}
