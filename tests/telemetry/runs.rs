//! How many runs a story makes, each recorded with its own traces; and a
//! verification, which records nothing.

use super::*;
use alchemy_domain_test::story::any_order;
use alchemy_domain_test::telemetry::Counter;
use alchemy_domain_test::verify::act;
use std::collections::HashSet;

/// The runs a story made: each sends its first command once, from no span.
fn runs(recorder: &Recorder, first: &str) -> usize {
    recorder
        .named(first)
        .iter()
        .filter(|send| parent(send).is_none())
        .count()
}

#[test]
fn a_story_with_one_order_runs_once() {
    let (story, recorder) = traced();
    let a1 = Account::at("a-1");
    story
        .scenario()
        .given(&a1, [deposited(5000, 5000)])
        .when(withdraw("a-1", 2000))
        .then(&a1, [withdrawn(2000, 3000)])
        .call(|score: &Score| score.account_id == "a-1")
        .succeed::<Score>(Scored { risk: 95.into() })
        .then(&a1, [AccountEvent::AccountFlagged { risk: 95.into() }])
        .check();
    assert_eq!(runs(&recorder, "Domain.send Account.WithdrawMoney"), 1);
}

#[test]
fn every_run_of_a_story_is_recorded_in_traces_of_its_own() {
    let recorder = Recorder::new();
    Story::new(notes())
        .telemetry(recorder.clone())
        .scenario()
        .when(Go)
        .then(&Start::at("s"), [StartEvent::Went])
        .then(
            &Log::at("l"),
            [any_order([noted("first"), noted("second")])],
        )
        .check();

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
fn a_verification_records_nothing() {
    let (story, recorder) = traced();
    Verify::new(&story)
        .commands([
            act(deposit("a-1", 700)),
            act(withdraw("a-1", 400)),
            act(withdraw("a-1", 1500)),
            act(RequestTransfer {
                transfer_id: "t-1".into(),
                from: "a-1".into(),
                to: "a-2".into(),
                amount: 300.into(),
            }),
        ])
        .answers::<Score>([Ok(Scored { risk: 99.into() })])
        .depth(3)
        .walks(10, 3)
        .run()
        .expect("no sequence breaks a rule");
    assert_eq!(recorder.spans(), Vec::new());
    assert_eq!(recorder.counters(), Vec::new());
    assert_eq!(recorder.histograms(), Vec::new());
}

// Two reactions to one event that write one instance, in either order: what
// the bank has none of (its two flags of one account are order-dependent).

/// Starts both reactions.
struct Start;
#[derive(Clone, Debug, PartialEq, Message)]
enum StartEvent {
    Went,
}
impl Aggregate for Start {
    const NAME: &'static str = "Start";
    type State = ();
    type Event = StartEvent;
    type Commands = Go;
    fn evolve((): (), _: &StartEvent, _: &Envelope<'_>) {}
}
#[derive(Clone, Debug, PartialEq, Message)]
struct Go;
impl Command for Go {
    const NAME: &'static str = "Go";
    type Rejection = Never;
    type Reply = ();
}
impl Handles<Go> for Start {
    fn target(_: &Go) -> String {
        "s".into()
    }
    fn decide((): &(), _: &Go, _: &Cx<'_>) -> Result<Vec<StartEvent>, Never> {
        Ok(vec![StartEvent::Went])
    }
    fn reply((): &(), _: &Go) {}
}

/// What the reactions note down.
struct Log;
#[derive(Clone, Debug, PartialEq, Message)]
enum LogEvent {
    Noted(String),
}
fn noted(text: &str) -> LogEvent {
    LogEvent::Noted(text.to_string())
}
impl Aggregate for Log {
    const NAME: &'static str = "Log";
    type State = ();
    type Event = LogEvent;
    type Commands = Note;
    fn evolve((): (), _: &LogEvent, _: &Envelope<'_>) {}
}
#[derive(Clone, Debug, PartialEq, Message)]
struct Note(String);
impl Command for Note {
    const NAME: &'static str = "Note";
    type Rejection = Never;
    type Reply = ();
}
impl Handles<Note> for Log {
    fn target(_: &Note) -> String {
        "l".into()
    }
    fn decide((): &(), note: &Note, _: &Cx<'_>) -> Result<Vec<LogEvent>, Never> {
        Ok(vec![LogEvent::Noted(note.0.clone())])
    }
    fn reply((): &(), _: &Note) {}
}

/// Notes "first" (or "second") down whenever the start goes.
#[derive(Default)]
struct Noting<const FIRST: bool>;
impl<const FIRST: bool> Policy for Noting<FIRST> {
    const NAME: &'static str = if FIRST { "First" } else { "Second" };
    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Start>();
    }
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
        .aggregate::<Start>()
        .aggregate::<Log>()
        .policy::<Noting<true>>()
        .policy::<Noting<false>>()
        .build()
        .expect("the notes are well defined")
}
