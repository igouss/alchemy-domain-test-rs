//! How many runs a story makes, each recorded with its own traces; and a
//! verification, which records nothing.

use super::*;
use alchemy_domain_test::story::any_order;
use alchemy_domain_test::telemetry::Counter;
use alchemy_domain_test::vault::Sealed;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Handles, Message, Model, Policy, Reacts,
    Story, Trigger, Verify, act, story,
};
use std::collections::HashSet;
use std::convert::Infallible;

/// The runs a story made: each sends its first command once, from no span.
fn runs(recorder: &Recorder, first: &str) -> usize {
    recorder.named(first).iter().filter(|send| parent(send).is_none()).count()
}

#[test]
#[story]
fn a_story_with_one_order_runs_once() {
    let (story, recorder) = traced();
    let a1 = Account::at("a-1");
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(
            &a1,
            [
                opened_by("sam"),
                AccountEvent::MoneyDeposited { amount: 90_000, balance_after: 90_000 },
            ],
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
        .check_on(&story);
    assert_eq!(runs(&recorder, "Domain.send Account.WithdrawMoney"), 1);
}

#[test]
#[story]
fn every_run_of_a_story_is_recorded_in_traces_of_its_own() {
    let recorder = Recorder::new();
    Story::new()
        .when(Go)
        .then(&Start::at("s"), [StartEvent::Went])
        .then(&Log::at("l"), [any_order([noted("first"), noted("second")])])
        .check_on(&InMemory::new(notes()).telemetry(recorder.clone()));

    // The two reactions write one log: the story runs once per order of them.
    let runs = runs(&recorder, "Domain.send Start.Go");
    assert_eq!(runs, 2);
    let sends = recorder.named("Domain.send Start.Go");
    let traces: HashSet<_> = sends.iter().map(|send| &send.context.trace_id).collect();
    assert_eq!(traces.len(), runs);
    assert_eq!(recorder.named("Domain.decide Log.Note").len(), 2 * runs);
    let notes = [
        (DomainAttribute::Aggregate, "Log"),
        (DomainAttribute::Command, "Note"),
        (DomainAttribute::Outcome, "accepted"),
    ];
    assert_eq!(recorder.counter(Counter::Commands, &notes), 2 * 2);
    all_ended_well(&recorder);
}

#[test]
#[story]
fn a_verification_records_nothing() {
    let recorder = Recorder::new();
    let story =
        InMemory::new(bank().unwrap()).stub::<Score>().stub::<Refund>().telemetry(recorder.clone());
    Verify::new(&story)
        .provide(CurrentActor::Customer("sam"))
        .commands([
            act(RegisterCustomer {
                customer_id: "sam",
                name: "sam",
                username: "sam",
                tax_id: "tax-sam",
            }),
            act(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }),
            act(OpenAccount { account_id: "a-2", owner: "sam", tax_id: "tax-sam" }),
            act(SetAddress { customer_id: "sam", address: Sealed::plain("sam", "1 Main St") }),
            // Settled before the account opens, it is refunded.
            act(RecordSettlement { account_id: "a-1", settlement_id: "st-1", amount: 90_000 }),
            // Past the day's review threshold, it is scored.
            act(WithdrawMoney { account_id: "a-1", amount: 60_000 }),
            act(RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: 300 }),
        ])
        .answers::<Score>([Ok(Scored { risk: 0.99 })])
        .answers::<Refund>([Ok(Refunded { refund_id: "re-1" })])
        .depth(4)
        .walks(10, 5)
        .run()
        .expect("no sequence breaks a rule");
    assert_eq!(recorder.spans(), Vec::new());
    assert_eq!(recorder.counters(), Vec::new());
    assert_eq!(recorder.histograms(), Vec::new());
}

// Two reactions to one event that write one instance, in either order: what

#[test]
#[story]
fn a_tracer_alone_records_spans_and_a_meter_alone_records_metrics() {
    let recorded = |story: InMemory, recorder: &Recorder| {
        Story::new()
            .provide(CurrentActor::Customer("sam"))
            .when(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" })
            .then(&Account::at("a-1"), [opened_by("sam")])
            .check_on(&story);
        (
            recorder.spans().is_empty(),
            recorder.counters().is_empty(),
            recorder.histograms().is_empty(),
        )
    };
    let traced = Recorder::new();
    let with_tracer = InMemory::new(bank().unwrap()).tracer(traced.clone());
    assert_eq!(recorded(with_tracer, &traced), (false, true, true));
    let metered = Recorder::new();
    let with_meter = InMemory::new(bank().unwrap()).meter(metered.clone());
    assert_eq!(recorded(with_meter, &metered), (true, false, false));
}
// the bank has none of.

/// Starts both reactions.
#[derive(Block)]
struct Start;
#[derive(Clone, Debug, PartialEq, Message)]
enum StartEvent {
    Went,
}
impl Aggregate for Start {
    type State = ();
    type Event = StartEvent;
    type Commands = Go;
    fn evolve((): (), _: &StartEvent, _: &Envelope<'_>) {}
}
#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Go;
impl Handles<Go> for Start {
    fn target(_: &Go) -> String {
        "s".into()
    }
    fn decide((): &(), _: &Go, _: &Cx<'_>) -> Result<Vec<StartEvent>, Infallible> {
        Ok(vec![StartEvent::Went])
    }
    fn reply((): &(), _: &Go) {}
}

/// What the reactions note down.
#[derive(Block)]
struct Log;
#[derive(Clone, Debug, PartialEq, Message)]
enum LogEvent {
    Noted(String),
}
fn noted(text: &str) -> LogEvent {
    LogEvent::Noted(text.to_string())
}
impl Aggregate for Log {
    type State = ();
    type Event = LogEvent;
    type Commands = Note;
    fn evolve((): (), _: &LogEvent, _: &Envelope<'_>) {}
}
#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Note(String);
impl Handles<Note> for Log {
    fn target(_: &Note) -> String {
        "l".into()
    }
    fn decide((): &(), note: &Note, _: &Cx<'_>) -> Result<Vec<LogEvent>, Infallible> {
        Ok(vec![LogEvent::Noted(note.0.clone())])
    }
    fn reply((): &(), _: &Note) {}
}

/// Notes "first" (or "second") down whenever the start goes.
#[derive(Default)]
struct Noting<const FIRST: bool>;
impl<const FIRST: bool> Block for Noting<FIRST> {
    const NAME: &'static str = if FIRST { "First" } else { "Second" };
}
impl<const FIRST: bool> Policy for Noting<FIRST> {
    type Sources = (Start,);
}
impl<const FIRST: bool> Reacts<Start> for Noting<FIRST> {
    fn reacts_to(_: &StartEvent) -> bool {
        true
    }
    async fn react(&self, cx: Effects, _: Trigger<Start>) {
        let text = if FIRST { "first" } else { "second" };
        let _ = cx.send(Note(text.to_string())).await;
    }
}

fn notes() -> Model {
    Model::builder("Notes")
        .aggregate(Start)
        .aggregate(Log)
        .policy(|_| Noting::<true>)
        .policy(|_| Noting::<false>)
        .build()
        .expect("the notes are well defined")
}

#[test]
#[story]
fn one_says_what_it_found_when_a_name_is_not_recorded_exactly_once() {
    let (story, recorder) = traced();
    Story::new()
        .given(
            &Account::at("a-1"),
            [opened_by("sam"), AccountEvent::MoneyDeposited { amount: 10, balance_after: 10 }],
        )
        .check_on(&story);
    let not_one = recorder.one("Domain.send Account.OpenAccount").expect_err("no send");
    assert_eq!(
        not_one.to_string(),
        "expected one span named Domain.send Account.OpenAccount, found 0; recorded: [Domain.projection Ledger, Domain.projection BalanceCards, Domain.projection AccountCards]"
    );
}

#[test]
#[story]
fn ids_count_up_as_hex_at_opentelemetrys_widths() {
    let (story, recorder) = traced();
    Story::new()
        .provide(CurrentActor::Customer("sam"))
        .when(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" })
        .then(&Account::at("a-1"), [opened_by("sam")])
        .when(DepositMoney { account_id: "a-1", amount: 5 })
        .then(&Account::at("a-1"), [AccountEvent::MoneyDeposited { amount: 5, balance_after: 5 }])
        .check_on(&story);
    let spans = recorder.spans();
    let ids: Vec<(&str, &str)> = (spans.iter().take(2))
        .map(|span| (span.context.trace_id.as_str(), span.context.span_id.as_str()))
        .collect();
    assert_eq!(
        ids,
        [
            ("00000000000000000000000000000001", "0000000000000001"),
            ("00000000000000000000000000000001", "0000000000000002"),
        ]
    );
    let second_root =
        (spans.iter()).filter(|span| parent(span).is_none()).nth(1).expect("a second root");
    assert_eq!(second_root.context.trace_id.as_str(), "00000000000000000000000000000002");
}
