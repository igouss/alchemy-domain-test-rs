//! A command's flow: its send and decide spans, what a policy does in
//! reaction, the handler's annotations, a rejection, and the commands counted.

use super::*;
use alchemy_domain_test::host::{Caller, Host, SendOptions};
use alchemy_domain_test::telemetry::{
    AttributeKey, AttributeValue, Attributes, Counter, Histogram, SpanContext, SpanEvent, SpanExit,
    SpanId, SpanKind, SpanName, SpanStart, SpanStatus, TraceId, Tracer,
};
use alchemy_domain_test::{Aggregate, Story, Timestamp, story};

/// A withdrawal over the day's review threshold, which `FraudReview`
/// scores (stubbed) as risky, and freezes the account.
#[story]
fn risky_withdrawal(story: &InMemory) {
    let a1 = Account::at("a-1");
    // The customer's id is not their name: a key is recorded, and no name is.
    let opened =
        AccountEvent::AccountOpened { customer_id: "c-1", owner: "sam", tax_id: "tax-sam" };
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(
            &a1,
            [opened, AccountEvent::MoneyDeposited { amount: 90_000, balance_after: 90_000 }],
        )
        .when(WithdrawMoney { account_id: "a-1", amount: 60_000 })
        .then(&a1, [AccountEvent::MoneyWithdrawn { amount: 60_000, balance_after: 30_000 }])
        .call(Score { account_id: "a-1", amount: 60_000 })
        .succeed::<Score>(Scored { risk: 0.95 })
        .then(
            &a1,
            [AccountEvent::AccountFrozen {
                reason: "fraud risk 0.95",
                by: CurrentActor::System("FraudReview"),
            }],
        )
        .check_on(story);
}

/// Upstream: Telemetry.test.ts "a command's whole flow is one trace, with one correlation id"
#[test]
fn a_commands_whole_flow_is_one_trace_with_one_correlation_id() {
    let (story, recorder) = traced();
    risky_withdrawal(&story);

    let send = one(&recorder, "Domain.send Account.WithdrawMoney");
    let withdrawal = one(&recorder, "Domain.decide Account.WithdrawMoney");
    let policy = one(&recorder, "Domain.policy FraudReview");
    let score = one(&recorder, "Domain.external FraudCheck.score");
    let freeze_send = one(&recorder, "Domain.send Account.FreezeAccount");
    let freeze = one(&recorder, "Domain.decide Account.FreezeAccount");

    // The story's command is a root; the decide continues its send.
    assert_eq!((send.kind, withdrawal.kind), (SpanKind::Client, SpanKind::Server));
    assert_eq!(parent(&send), None);
    assert_eq!(parent(&withdrawal), Some(&send.context));
    // The policy continues the withdrawal's trace, and what it calls and
    // sends continue the policy's.
    assert_eq!(policy.kind, SpanKind::Consumer);
    assert_eq!(parent(&policy), Some(&withdrawal.context));
    assert_eq!((score.kind, parent(&score)), (SpanKind::Client, Some(&policy.context)));
    assert_eq!(parent(&freeze_send), Some(&policy.context));
    assert_eq!(parent(&freeze), Some(&freeze_send.context));
    for span in [&withdrawal, &policy, &score, &freeze_send, &freeze] {
        assert_eq!(span.context.trace_id, send.context.trace_id, "{}", span.name);
    }

    // One correlation id, the story command's id, end to end.
    assert_eq!(text(&withdrawal, DomainAttribute::CommandId).as_deref(), Some("story:3"));
    for span in [&send, &withdrawal, &policy, &freeze_send, &freeze] {
        assert_eq!(
            text(span, DomainAttribute::CorrelationId).as_deref(),
            Some("story:3"),
            "{}",
            span.name
        );
    }
    // What the policy sends has an id of its own.
    assert_eq!(
        text(&freeze, DomainAttribute::CommandId).as_deref(),
        Some("policy FraudReview ← DailyOutflowExceeded (DailyOutflow/a-1#1):1")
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

    let freeze = one(&recorder, "Domain.decide Account.FreezeAccount");
    assert_eq!(
        freeze.attributes,
        vec![
            (DomainAttribute::Aggregate.into(), "Account".into()),
            (DomainAttribute::Command.into(), "FreezeAccount".into()),
            (DomainAttribute::Id.into(), "a-1".into()),
            (DomainAttribute::Stream.into(), "Account/a-1".into()),
            (
                DomainAttribute::CommandId.into(),
                "policy FraudReview ← DailyOutflowExceeded (DailyOutflow/a-1#1):1".into()
            ),
            (DomainAttribute::CorrelationId.into(), "story:3".into()),
            (DomainAttribute::Outcome.into(), "accepted".into()),
            (DomainAttribute::Events.into(), 1_i64.into()),
            (DomainAttribute::Version.into(), 4_i64.into()),
        ]
    );
    let (SpanStatus::Ended { at, .. }, [event]) = (&freeze.status, freeze.events.as_slice()) else {
        panic!("one event on an ended span: {freeze:?}");
    };
    assert_eq!(
        event,
        &SpanEvent {
            name: "AccountFrozen",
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
    assert_eq!(withdrawal.attribute("account.amount"), Some(&60_000));
    assert_eq!(withdrawal.attribute("account.balance"), Some(&90_000));
    assert_eq!(withdrawal.attribute(DomainAttribute::Outcome), Some(&"accepted"));
    // Each event is a span event, carrying its position and nothing from its payload.
    let names: Vec<_> = withdrawal.events.iter().map(|event| event.name.as_str()).collect();
    assert_eq!(names, ["MoneyWithdrawn"]);
    assert_eq!(withdrawal.events[0].attributes, vec![(DomainAttribute::Seq.into(), 3_i64.into())]);

    // Nothing from a payload is recorded unless a handler annotates it.
    let freeze = one(&recorder, "Domain.decide Account.FreezeAccount");
    let keys: Vec<AttributeKey> = freeze.attributes.iter().map(|(key, _)| key.clone()).collect();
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
    let leaked: Vec<String> =
        values(&recorder.spans()).into_iter().filter(|value| value.contains("sam")).collect();
    assert!(leaked.is_empty(), "{leaked:?}");

    // Nor what a command and its event carry redacted.
    let (story, recorder) = traced();
    Story::new()
        .provide(CurrentActor::Customer("kim"))
        .when(OpenAccount { account_id: "a-2", owner: "kim", tax_id: "tax-kim" })
        .then(&Account::at("a-2"), [opened_by("kim")])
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
        .provide(CurrentActor::System("bank"))
        .given(
            &Account::at("a-1"),
            [opened_by("sam"), AccountEvent::MoneyDeposited { amount: 10, balance_after: 10 }],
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
            [opened_by("sam"), AccountEvent::MoneyDeposited { amount: 10, balance_after: 10 }],
        )
        .check_on(&story);

    // History is no command: no send or decide, and no view folds it or policy
    // reacts to it. Projections handle it, each in a trace of its own.
    let names: Vec<String> = recorder.spans().iter().map(|span| span.name.to_string()).collect();
    assert_eq!(
        names,
        [
            "Domain.projection Ledger",
            "Domain.projection BalanceCards",
            "Domain.projection AccountCards",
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
    assert_eq!(recorder.counters(), ["Ledger", "BalanceCards", "AccountCards"].map(ran));
    all_ended_well(&recorder);
}

/// Upstream: Telemetry.test.ts "counts commands by outcome"
#[test]
#[story]
fn counts_commands_by_outcome() {
    let (story, recorder) = traced();
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(
            &Account::at("a-1"),
            [opened_by("sam"), AccountEvent::MoneyDeposited { amount: 10, balance_after: 10 }],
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

#[test]
#[story]
fn a_command_sent_by_a_caller_continues_the_span_it_is_made_in() {
    let recorder = Recorder::new();
    let host = Host::builder(bank().unwrap())
        .provide(CurrentActor::Customer("sam".into()))
        .telemetry(recorder.clone())
        .build()
        .expect("a host");
    let request = SpanContext {
        trace_id: TraceId::new("request-trace"),
        span_id: SpanId::new("request-span"),
        sampled: true,
    };
    let open = OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" };
    let in_request = SendOptions::default().by(Caller::new().within(request.clone()));
    host.send_with(open, in_request).expect("an account");
    host.send(DepositMoney { account_id: "a-1", amount: 5 }).expect("a deposit");
    assert_eq!(parent(&one(&recorder, "Domain.send Account.OpenAccount")), Some(&request));
    assert_eq!(parent(&one(&recorder, "Domain.send Account.DepositMoney")), None);
}

#[test]
fn a_policy_and_the_call_it_makes_carry_upstreams_attributes() {
    let (story, recorder) = traced();
    risky_withdrawal(&story);

    let keys = |span: &RecordedSpan| -> Vec<String> {
        span.attributes.iter().map(|(key, _)| key.to_string()).collect()
    };
    let policy = one(&recorder, "Domain.policy FraudReview");
    assert_eq!(
        keys(&policy),
        [
            "domain.policy",
            "domain.key",
            "domain.source",
            "domain.seq",
            "domain.event",
            "domain.command_id",
            "domain.correlation_id"
        ]
    );
    assert_eq!(text(&policy, DomainAttribute::Event).as_deref(), Some("DailyOutflowExceeded"));
    let score = one(&recorder, "Domain.external FraudCheck.score");
    assert_eq!(keys(&score), ["domain.system", "domain.operation"]);
    assert_eq!(text(&score, DomainAttribute::System).as_deref(), Some("FraudCheck"));
    assert_eq!(text(&score, DomainAttribute::Operation).as_deref(), Some("score"));
}

/// Records every span but a policy's.
struct NoPolicies(Recorder);

impl Tracer for NoPolicies {
    fn start(&self, span: SpanStart) -> Option<SpanContext> {
        if matches!(span.name, SpanName::Policy(_)) { None } else { self.0.start(span) }
    }
    fn attribute(&self, span: &SpanContext, key: AttributeKey, value: AttributeValue) {
        self.0.attribute(span, key, value);
    }
    fn event(&self, span: &SpanContext, name: &str, at: Timestamp, attributes: Attributes) {
        self.0.event(span, name, at, attributes);
    }
    fn end(&self, span: &SpanContext, at: Timestamp, exit: SpanExit) {
        self.0.end(span, at, exit);
    }
}

#[test]
fn a_span_a_tracer_does_not_record_leaves_what_it_would_have_parented_a_root() {
    let recorder = Recorder::new();
    let story = InMemory::new(bank().unwrap()).stub::<Score>().tracer(NoPolicies(recorder.clone()));
    risky_withdrawal(&story);

    assert_eq!(recorder.named("Domain.policy FraudReview"), Vec::new());
    let withdrawal = one(&recorder, "Domain.decide Account.WithdrawMoney");
    for name in ["Domain.external FraudCheck.score", "Domain.send Account.FreezeAccount"] {
        let span = one(&recorder, name);
        assert_eq!(parent(&span), None, "{name}");
        assert_ne!(span.context.trace_id, withdrawal.context.trace_id, "{name}");
    }
    all_ended_well(&recorder);
}
