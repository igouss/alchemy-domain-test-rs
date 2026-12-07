//! A command's flow: its send and decide spans, what a policy does in
//! reaction, the handler's annotations, a rejection, and the commands counted.

use super::*;
use alchemy_domain_test::telemetry::{
    AttributeKey, Counter, Histogram, SpanEvent, SpanKind, SpanStatus,
};

/// A withdrawal `FraudScreening` scores (stubbed) as risky, and flags.
#[story]
fn risky_withdrawal(story: &InMemory) {
    let a1 = Account::at("a-1");
    Story::new()
        .given(
            &a1,
            [opened("sam"), AccountEvent::MoneyDeposited { amount: 5000, balance_after: 5000 }],
        )
        .when(WithdrawMoney { account_id: "a-1", amount: 2000 })
        .then(&a1, [AccountEvent::MoneyWithdrawn { amount: 2000, balance_after: 3000 }])
        .call(|score: &Score| score.account_id == "a-1")
        .succeed::<Score>(Scored { risk: 95 })
        .then(&a1, [AccountEvent::AccountFlagged { risk: 95 }])
        .check_on(story);
}

/// Upstream: Telemetry.test.ts "a command's whole flow is one trace, with one correlation id"
#[test]
fn a_commands_whole_flow_is_one_trace_with_one_correlation_id() {
    let (story, recorder) = traced();
    risky_withdrawal(&story);

    let send = one(&recorder, "Domain.send Account.WithdrawMoney");
    let withdrawal = one(&recorder, "Domain.decide Account.WithdrawMoney");
    let policy = one(&recorder, "Domain.policy FraudScreening");
    let score = one(&recorder, "Domain.external FraudCheck.score");
    let flag_send = one(&recorder, "Domain.send Account.FlagAccount");
    let flag = one(&recorder, "Domain.decide Account.FlagAccount");

    // The story's command is a root; the decide continues its send.
    assert_eq!((send.kind, withdrawal.kind), (SpanKind::Client, SpanKind::Server));
    assert_eq!(parent(&send), None);
    assert_eq!(parent(&withdrawal), Some(&send.context));
    // The policy continues the withdrawal's trace, and what it calls and
    // sends continue the policy's.
    assert_eq!(policy.kind, SpanKind::Consumer);
    assert_eq!(parent(&policy), Some(&withdrawal.context));
    assert_eq!((score.kind, parent(&score)), (SpanKind::Client, Some(&policy.context)));
    assert_eq!(parent(&flag_send), Some(&policy.context));
    assert_eq!(parent(&flag), Some(&flag_send.context));
    for span in [&withdrawal, &policy, &score, &flag_send, &flag] {
        assert_eq!(span.context.trace_id, send.context.trace_id, "{}", span.name);
    }

    // One correlation id, the story command's id, end to end.
    assert_eq!(text(&withdrawal, DomainAttribute::CommandId).as_deref(), Some("story:2"));
    for span in [&send, &withdrawal, &policy, &flag_send, &flag] {
        assert_eq!(
            text(span, DomainAttribute::CorrelationId).as_deref(),
            Some("story:2"),
            "{}",
            span.name
        );
    }
    // What the policy sends has an id of its own.
    assert_eq!(
        text(&flag, DomainAttribute::CommandId).as_deref(),
        Some("policy FraudScreening ← MoneyWithdrawn (Account/a-1#3):1")
    );
    all_ended_well(&recorder);
}

#[test]
#[story]
fn a_decide_span_carries_upstreams_attributes_and_an_event_per_event() {
    let (story, recorder) = traced();
    risky_withdrawal(&story);

    let send = one(&recorder, "Domain.send Account.WithdrawMoney");
    let keys = |span: &RecordedSpan| -> Vec<String> {
        span.attributes.iter().map(|(key, _)| key.to_string()).collect()
    };
    assert_eq!(
        keys(&send),
        [
            "domain.aggregate",
            "domain.id",
            "domain.command_id",
            "domain.correlation_id",
            "domain.outcome"
        ]
    );
    assert_eq!(send.attribute(DomainAttribute::Outcome), Some(&"accepted"));

    let flag = one(&recorder, "Domain.decide Account.FlagAccount");
    assert_eq!(
        flag.attributes,
        vec![
            (DomainAttribute::Aggregate.into(), "Account".into()),
            (DomainAttribute::Command.into(), "FlagAccount".into()),
            (DomainAttribute::Id.into(), "a-1".into()),
            (DomainAttribute::Stream.into(), "Account/a-1".into()),
            (
                DomainAttribute::CommandId.into(),
                "policy FraudScreening ← MoneyWithdrawn (Account/a-1#3):1".into()
            ),
            (DomainAttribute::CorrelationId.into(), "story:2".into()),
            (DomainAttribute::Outcome.into(), "accepted".into()),
            (DomainAttribute::Events.into(), 1_i64.into()),
            (DomainAttribute::Version.into(), 4_i64.into()),
        ]
    );
    let (SpanStatus::Ended { at, .. }, [event]) = (&flag.status, flag.events.as_slice()) else {
        panic!("one event on an ended span: {flag:?}");
    };
    assert_eq!(
        event,
        &SpanEvent {
            name: "AccountFlagged",
            at: *at,
            attributes: vec![(DomainAttribute::Seq.into(), 4_i64.into())],
        }
    );
}

/// Upstream: Telemetry.test.ts "records only what a handler annotates on the engine's span"
#[test]
#[story]
fn records_only_what_a_handler_annotates_on_the_engines_span() {
    let (story, recorder) = traced();
    risky_withdrawal(&story);

    let withdrawal = one(&recorder, "Domain.decide Account.WithdrawMoney");
    assert_eq!(withdrawal.attribute("account.amount"), Some(&2000));
    assert_eq!(withdrawal.attribute("account.balance"), Some(&5000));
    assert_eq!(withdrawal.attribute(DomainAttribute::Outcome), Some(&"accepted"));
    // Each event is a span event, carrying its position and nothing from its payload.
    let names: Vec<_> = withdrawal.events.iter().map(|event| event.name.as_str()).collect();
    assert_eq!(names, ["MoneyWithdrawn"]);
    assert_eq!(withdrawal.events[0].attributes, vec![(DomainAttribute::Seq.into(), 3_i64.into())]);

    // Nothing from a payload is recorded unless a handler annotates it.
    let flag = one(&recorder, "Domain.decide Account.FlagAccount");
    let keys: Vec<AttributeKey> = flag.attributes.iter().map(|(key, _)| key.clone()).collect();
    assert_eq!(
        keys,
        [
            DomainAttribute::Aggregate,
            DomainAttribute::Command,
            DomainAttribute::Id,
            DomainAttribute::Stream,
            DomainAttribute::CommandId,
            DomainAttribute::CorrelationId,
            DomainAttribute::Outcome,
            DomainAttribute::Events,
            DomainAttribute::Version,
        ]
        .map(AttributeKey::Domain)
    );
    assert!(values(&recorder.spans()).iter().all(|value| !value.contains("sam")));

    // Nor what a command and its event carry redacted.
    let (story, recorder) = traced();
    Story::new()
        .when(OpenAccount { account_id: "a-2", owner: "kim", tax_id: "tax-kim" })
        .then(&Account::at("a-2"), [opened("kim")])
        .check_on(&story);
    let open = one(&recorder, "Domain.decide Account.OpenAccount");
    assert_eq!(open.events[0].attributes, vec![(DomainAttribute::Seq.into(), 1_i64.into())]);
    let decided = values(std::slice::from_ref(&open));
    assert!(decided.iter().all(|value| !value.contains("kim")), "{decided:?}");
    let everywhere = values(&recorder.spans());
    assert!(everywhere.iter().all(|value| !value.contains("tax-kim")), "{everywhere:?}");
}

/// Every attribute value of the spans and their events.
fn values(spans: &[RecordedSpan]) -> Vec<String> {
    (spans.iter())
        .flat_map(|span| {
            let events = span.events.iter().flat_map(|event| event.attributes.iter());
            span.attributes
                .iter()
                .chain(events)
                .map(|(_, value)| value.to_string())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Upstream: Telemetry.test.ts "a rejection is an outcome, not an error"
#[test]
#[story]
fn a_rejection_is_an_outcome_not_an_error() {
    let (story, recorder) = traced();
    Story::new()
        .given(
            &Account::at("a-1"),
            [AccountEvent::MoneyDeposited { amount: 10, balance_after: 10 }],
        )
        .when(WithdrawMoney { account_id: "a-1", amount: 40 })
        .rejected(WithdrawRejection::InsufficientFunds { balance: 10, requested: 40 })
        .check_on(&story);

    let withdrawal = one(&recorder, "Domain.decide Account.WithdrawMoney");
    assert_eq!(withdrawal.attribute(DomainAttribute::Outcome), Some(&"InsufficientFunds"));
    assert_eq!(withdrawal.attribute("account.balance"), Some(&10));
    assert_eq!(withdrawal.events, Vec::new());
    let send = one(&recorder, "Domain.send Account.WithdrawMoney");
    assert_eq!(send.attribute(DomainAttribute::Outcome), Some(&"InsufficientFunds"));
    all_ended_well(&recorder);
    for span in [&withdrawal, &send] {
        assert_eq!(exit(span), &SpanExit::Success, "{}", span.name);
    }
}

#[test]
#[story]
fn a_given_step_sends_and_decides_nothing() {
    let (story, recorder) = traced();
    Story::new()
        .given(
            &Account::at("a-1"),
            [opened("sam"), AccountEvent::MoneyDeposited { amount: 10, balance_after: 10 }],
        )
        .check_on(&story);

    // History is no command: no send or decide, and no view folds it or policy
    // reacts to it. Projections handle it, each in a trace of its own.
    let names: Vec<String> = recorder.spans().iter().map(|span| span.name.to_string()).collect();
    assert_eq!(
        names,
        [
            "Domain.projection Ledger",
            "Domain.projection AccountCards",
            "Domain.projection HolderCards",
        ]
    );
    for span in recorder.spans() {
        assert_eq!((parent(&span), linked(&span).len()), (None, 0));
        assert_eq!(text(&span, DomainAttribute::CorrelationId).as_deref(), Some("given"));
    }
    let ran = |consumer: &str| {
        let attributes = [
            (DomainAttribute::Kind, "projection"),
            (DomainAttribute::Consumer, consumer),
            (DomainAttribute::Outcome, "ok"),
        ];
        (Counter::Runs, attributes.map(|(key, value)| (key, value.to_string())).to_vec(), 1)
    };
    assert_eq!(recorder.counters(), ["Ledger", "AccountCards", "HolderCards"].map(ran));
    all_ended_well(&recorder);
}

/// Upstream: Telemetry.test.ts "counts commands by outcome"
#[test]
#[story]
fn counts_commands_by_outcome() {
    let (story, recorder) = traced();
    Story::new()
        .given(
            &Account::at("a-1"),
            [AccountEvent::MoneyDeposited { amount: 10, balance_after: 10 }],
        )
        .when(WithdrawMoney { account_id: "a-1", amount: 40 })
        .rejected(WithdrawRejection::InsufficientFunds { balance: 10, requested: 40 })
        .when(WithdrawMoney { account_id: "a-1", amount: 5 })
        .then(&Account::at("a-1"), [AccountEvent::MoneyWithdrawn { amount: 5, balance_after: 5 }])
        .check_on(&story);

    let withdrawals = |outcome| {
        recorder.counter(
            Counter::Commands,
            &[
                (DomainAttribute::Aggregate, "Account"),
                (DomainAttribute::Command, "WithdrawMoney"),
                (DomainAttribute::Outcome, outcome),
            ],
        )
    };
    assert_eq!((withdrawals("InsufficientFunds"), withdrawals("accepted")), (1, 1));
    let events =
        [(DomainAttribute::Aggregate, "Account"), (DomainAttribute::Event, "MoneyWithdrawn")];
    assert_eq!(recorder.counter(Counter::Events, &events), 1);
    // A story's clock stands still while a command is decided.
    let timed =
        [(DomainAttribute::Aggregate, "Account"), (DomainAttribute::Command, "WithdrawMoney")];
    assert_eq!(recorder.histogram(Histogram::CommandDuration, &timed), [0, 0]);
}
