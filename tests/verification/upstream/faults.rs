//! Mirrors `test/Faults.test.ts`: the kernel delivers an event to a policy at least once, and runs
//! the reactions that wait at the same time in no set order. Each model here keeps its rule when
//! every event is handled once and in the order written, and breaks it otherwise.

use crate::printed::{failed_at, printed_stories};
use crate::snapshot::assert_snapshot;
use alchemy_domain_test::saga::Operation;
use alchemy_domain_test::story::{ScriptStep, StepKind};
use alchemy_domain_test::verify::{Found, Injected, Report, Rule, RuleId, Sequence, Standing};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Handles, InMemory, Message, Model, Policy,
    Reacts, Story, Trigger, Verify, act, rule, story,
};
use std::convert::Infallible;

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum RoundEvent {
    Opened,
}

/// A round, opened once (`test/fixtures/Tally.model.ts`).
#[derive(Debug, Block)]
pub(super) struct Round;

impl Aggregate for Round {
    type State = bool;
    type Event = RoundEvent;
    type Commands = OpenRound;
    fn evolve(_: bool, _: &RoundEvent, _: &Envelope<'_>) -> bool {
        true
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct AlreadyOpen;

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = AlreadyOpen)]
pub(super) struct OpenRound {
    pub id: String,
}

impl Handles<OpenRound> for Round {
    fn target(command: &OpenRound) -> String {
        command.id.clone()
    }
    fn decide(open: &bool, _: &OpenRound, _: &Cx<'_>) -> Result<Vec<RoundEvent>, AlreadyOpen> {
        if *open { Err(AlreadyOpen) } else { Ok(vec![RoundEvent::Opened]) }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum ScoreEvent {
    OneAdded,
    Doubled,
}

/// A round's score, kept under the round's id.
#[derive(Debug, Block)]
pub(super) struct Score;

impl Aggregate for Score {
    type State = i64;
    type Event = ScoreEvent;
    type Commands = (AddOne, Double);
    fn evolve(points: i64, event: &ScoreEvent, _: &Envelope<'_>) -> i64 {
        match event {
            ScoreEvent::OneAdded => points + 1,
            ScoreEvent::Doubled => points * 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct AddOne {
    pub id: String,
}

impl Handles<AddOne> for Score {
    fn target(command: &AddOne) -> String {
        command.id.clone()
    }
    fn decide(_: &i64, _: &AddOne, _: &Cx<'_>) -> Result<Vec<ScoreEvent>, Infallible> {
        Ok(vec![ScoreEvent::OneAdded])
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct Double {
    pub id: String,
}

impl Handles<Double> for Score {
    fn target(command: &Double) -> String {
        command.id.clone()
    }
    fn decide(_: &i64, _: &Double, _: &Cx<'_>) -> Result<Vec<ScoreEvent>, Infallible> {
        Ok(vec![ScoreEvent::Doubled])
    }
}

/// Whenever a round opens, give it a point.
#[derive(Debug, Policy)]
#[policy(sources(Round))]
pub(super) struct Award;

impl Reacts<Round> for Award {
    async fn react(&self, cx: Effects, trigger: Trigger<Round>) {
        let _ = cx.send(AddOne { id: trigger.source.id().into() }).await;
    }
}

/// Whenever a round opens, double its score.
#[derive(Debug, Policy)]
#[policy(sources(Round))]
pub(super) struct Bonus;

impl Reacts<Round> for Bonus {
    async fn react(&self, cx: Effects, trigger: Trigger<Round>) {
        let _ = cx.send(Double { id: trigger.source.id().into() }).await;
    }
}

/// Two policies react to the same event and write the same score. Award is listed first, so a
/// reader expects a point, then the bonus: two points. Nothing promises that order.
fn tally() -> InMemory {
    InMemory::new(
        Model::builder("Tally")
            .aggregate(Round)
            .aggregate(Score)
            .policy(|_| Award)
            .policy(|_| Bonus)
            .invariant(
                "AnOpenRoundScoresTwo",
                rule!(|tally| (tally.instances(Score)).all(|(_, points)| *points == 2)),
            )
            .build()
            .expect("the tally is well defined"),
    )
}

#[story]
fn verify(reorder: bool) -> Verify {
    let open = act(OpenRound { id: "r" });
    Verify::new(&tally()).commands([open]).depth(1).walks(0, 0).redeliver(false).reorder(reorder)
}

/// Mirrors "two reactions to one event run in either order". In the order written the rule
/// holds; the search with `reorder` also runs the bonus first, and nothing doubled is nothing.
/// (walks.rs's doors pin that walks, picking orders at random, reach such a rule without it.)
#[test]
#[story]
fn two_reactions_to_one_event_run_in_either_order() {
    let written = verify(false).run().expect("in the order written, the round scores two");
    assert_eq!(written.rules()[0].standing(), Standing::Checked);
    assert_eq!(written.sequences(), 1);

    let any = verify(true).run().expect_err("the bonus first scores one");
    assert_snapshot!("two_reactions_to_one_event_run_in_either_order", any.message());
    let rule = any.report().rule(&RuleId::new("Tally", "AnOpenRoundScoresTwo")).expect("its rule");
    let breach = rule.breach().expect("the rule is broken");
    assert_eq!((breach.found(), breach.commands()), (Found::Searched, 1));
    assert_eq!(
        breach.sequence(),
        &Sequence::Model {
            steps: vec![
                ScriptStep::When("OpenRound { id: \"r\" }"),
                ScriptStep::Then {
                    aggregate: "Round",
                    target: "r",
                    events: vec!["RoundEvent::Opened"]
                },
                ScriptStep::Then {
                    aggregate: "Score",
                    target: "r",
                    events: vec!["ScoreEvent::Doubled", "ScoreEvent::OneAdded"],
                },
                ScriptStep::HoldsRule { owner: "Tally", rule: "AnOpenRoundScoresTwo" },
            ],
            out_of_order: true,
        }
    );
    // The story printed pastes, and says the order that broke the rule: in the order written
    // the score takes its point first, so its third step fails there, before the rule is held.
    let pasted = Story::new()
        .when(OpenRound { id: "r" })
        .then(Round::at("r"), [RoundEvent::Opened])
        .then(Score::at("r"), [ScoreEvent::Doubled, ScoreEvent::OneAdded])
        .holds_rule("Tally", "AnOpenRoundScoresTwo");
    assert_eq!([pasted.to_string()], printed_stories(any.message()).as_slice());
    let failure = pasted.outcome_on(&tally()).expect_err("the order written");
    assert_eq!(
        failed_at(&failure),
        (3, StepKind::Then, "Score/r: ScoreEvent::Doubled, ScoreEvent::OneAdded")
    );
}

// --------------------------------------------- tickets (test/fixtures/Ticket.model.ts)

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum SeatEvent {
    Booked,
}

/// A seat, booked once.
#[derive(Debug, Block)]
pub(super) struct Seat;

impl Aggregate for Seat {
    type State = bool;
    type Event = SeatEvent;
    type Commands = BookSeat;
    fn evolve(_: bool, _: &SeatEvent, _: &Envelope<'_>) -> bool {
        true
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct AlreadyBooked;

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = AlreadyBooked)]
pub(super) struct BookSeat {
    pub id: String,
}

impl Handles<BookSeat> for Seat {
    fn target(command: &BookSeat) -> String {
        command.id.clone()
    }
    fn decide(booked: &bool, _: &BookSeat, _: &Cx<'_>) -> Result<Vec<SeatEvent>, AlreadyBooked> {
        if *booked { Err(AlreadyBooked) } else { Ok(vec![SeatEvent::Booked]) }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum TicketEvent {
    Issued { seat: String },
}

/// A ticket, for the seat it was issued for.
#[derive(Debug, Block)]
pub(super) struct Ticket;

impl Aggregate for Ticket {
    type State = Option<String>;
    type Event = TicketEvent;
    type Commands = IssueTicket;
    fn evolve(_: Option<String>, event: &TicketEvent, _: &Envelope<'_>) -> Option<String> {
        let TicketEvent::Issued { seat } = event;
        Some(seat.clone())
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct IssueTicket {
    pub id: String,
    pub seat: String,
}

impl Handles<IssueTicket> for Ticket {
    fn target(command: &IssueTicket) -> String {
        command.id.clone()
    }
    fn decide(
        seat: &Option<String>,
        command: &IssueTicket,
        _: &Cx<'_>,
    ) -> Result<Vec<TicketEvent>, Infallible> {
        Ok(match seat {
            None => vec![TicketEvent::Issued { seat: command.seat.clone() }],
            Some(_) => Vec::new(),
        })
    }
}

/// Hands out ticket numbers. It never gives the same one twice.
#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct Next;

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct Numbered {
    pub number: String,
}

impl Operation for Next {
    const SYSTEM: &'static str = "Numbers";
    const NAME: &'static str = "next";
    type Output = Numbered;
    type Error = Infallible;
}

/// Whenever a seat is booked, issue a ticket under the next number.
#[derive(Debug, Policy)]
#[policy(sources(Seat))]
pub(super) struct Issue;

impl Reacts<Seat> for Issue {
    async fn react(&self, cx: Effects, trigger: Trigger<Seat>) {
        let Ok(Numbered { number }) = cx.call(Next).await;
        let _ = cx.send(IssueTicket { id: number, seat: trigger.source.id().into() }).await;
    }
}

/// A seat gets one ticket, as long as its event is handled once. The ticket's id comes from
/// outside, so handling the event again asks for another number and issues a second ticket: the
/// kernel's command ids do not help, because the second command goes to another instance.
fn tickets() -> InMemory {
    let model = Model::builder("Tickets")
        .aggregate(Seat)
        .aggregate(Ticket)
        .policy(|_| Issue)
        .invariant(
            "OneTicketPerSeat",
            rule!(|tickets| {
                (tickets.instances(Seat)).all(|(seat, _)| {
                    let issued =
                        |(_, held): &(_, &Option<String>)| held.as_deref() == Some(seat.id());
                    tickets.instances(Ticket).filter(issued).count() <= 1
                })
            }),
        )
        .build()
        .expect("the tickets are well defined");
    InMemory::new(model).stub::<Next>()
}

/// Numbers hands out the numbers given, in turn, as the search picks them.
#[story]
fn issuing(numbers: &[&str], redeliver: bool) -> Verify {
    let answers = numbers.iter().map(|number| Ok(Numbered { number: (*number).to_string() }));
    Verify::new(&tickets())
        .commands([act(BookSeat { id: "s" })])
        .answers::<Next>(answers)
        .depth(1)
        .walks(0, 0)
        .reorder(false)
        .redeliver(redeliver)
}

/// Mirrors "an event delivered twice is handled twice, and only the kernel's command ids make
/// that safe". Upstream's solver picks a second number; here Numbers is given two to pick from.
#[test]
#[story]
fn an_event_delivered_twice_is_handled_twice_and_only_the_kernels_command_ids_make_that_safe() {
    let once = issuing(&["1", "2"], false).run().expect("handled once, a seat gets one ticket");
    assert_eq!(once.rules()[0].standing(), Standing::Checked);
    assert_eq!((once.faults(), calls(&once)), (&[][..], vec![]));

    let twice = issuing(&["1", "2"], true).run().expect_err("the second number, a second ticket");
    assert_snapshot!("an_event_delivered_twice_is_handled_twice", twice.message());
    let report = twice.report();
    assert_eq!(report.faults(), [Injected::Redeliver]);
    assert_eq!(calls(report), [("Numbers", "next", "Issue")]);
    let rule = report.rule(&RuleId::new("Tickets", "OneTicketPerSeat"));
    let breach = rule.and_then(Rule::breach).expect("the rule is broken");
    let then =
        |aggregate, target, event| ScriptStep::Then { aggregate, target, events: vec![event] };
    let ticket = "TicketEvent::Issued { seat: \"s\" }";
    assert_eq!(
        breach.sequence(),
        &Sequence::Model {
            steps: vec![
                ScriptStep::When("BookSeat { id: \"s\" }".into()),
                ScriptStep::Call { operation: "Next".into(), args: "Next".into() },
                ScriptStep::Succeed {
                    operation: "Next".into(),
                    output: "Numbered { number: \"1\" }".into()
                },
                ScriptStep::Redelivered("Issue".into()),
                ScriptStep::Call { operation: "Next".into(), args: "Next".into() },
                ScriptStep::Succeed {
                    operation: "Next".into(),
                    output: "Numbered { number: \"2\" }".into()
                },
                then("Seat".into(), "s".into(), "SeatEvent::Booked".into()),
                then("Ticket".into(), "1".into(), ticket.into()),
                then("Ticket".into(), "2".into(), ticket.into()),
                ScriptStep::HoldsRule { owner: "Tickets".into(), rule: "OneTicketPerSeat".into() },
            ],
            out_of_order: false,
        }
    );
    // The story printed says a story does not deliver an event twice: pasted, its comment aside,
    // it writes itself back, and the policy, handling the event once, never makes the second call.
    assert!(
        twice.message().contains("so pasted it does not replay the second delivery"),
        "{twice}"
    );
    let pasted = Story::new()
        .when(BookSeat { id: "s" })
        .call(Next)
        .succeed::<Next>(Numbered { number: "1" })
        .call(Next)
        .succeed::<Next>(Numbered { number: "2" })
        .then(Seat::at("s"), [SeatEvent::Booked])
        .then(Ticket::at("1"), [TicketEvent::Issued { seat: "s" }])
        .then(Ticket::at("2"), [TicketEvent::Issued { seat: "s" }])
        .holds_rule("Tickets", "OneTicketPerSeat");
    let printed = printed_stories(twice.message());
    let uncommented: Vec<&str> =
        printed[0].lines().filter(|line| !line.trim_start().starts_with("//")).collect();
    assert_eq!(pasted.to_string(), uncommented.join("\n"));
    let failure = pasted.outcome_on(&tickets()).expect_err("delivered once");
    assert_eq!(failed_at(&failure), (4, StepKind::Call, "Numbers.next"));
}

/// Whenever a round opens, draw a number, then give the round a point: drawing makes its delivery
/// one that comes again.
#[derive(Debug, Policy)]
#[policy(sources(Round))]
pub(super) struct Draw;

impl Reacts<Round> for Draw {
    async fn react(&self, cx: Effects, trigger: Trigger<Round>) {
        let Ok(Numbered { .. }) = cx.call(Next).await;
        let _ = cx.send(AddOne { id: trigger.source.id().into() }).await;
    }
}

/// A round's score takes its one point once, however often the event that sends it comes.
fn draws() -> InMemory {
    let model = Model::builder("Draws")
        .aggregate(Round)
        .aggregate(Score)
        .policy(|_| Draw)
        .invariant(
            "EveryScoreIsOne",
            rule!(|draws| (draws.instances(Score)).all(|(_, points)| *points == 1)),
        )
        .build()
        .expect("the draws are well defined");
    InMemory::new(model).stub::<Next>()
}

/// Mirrors "a command a policy sent once is not run again when its event comes again". Neither
/// Tally policy calls a system or has a command refused, so neither is delivered again, as
/// upstream's. Draw calls one, so its delivery comes again (its call is repeated) and sends its
/// `AddOne` again under the same id: the score takes it once, and stays at one point.
#[test]
#[story]
fn a_command_a_policy_sent_once_is_not_run_again_when_its_event_comes_again() {
    let open = act(OpenRound { id: "r" });
    let tally = Verify::new(&tally()).commands([open.clone()]).depth(1).walks(0, 0).reorder(false);
    let report = tally.redeliver(true).run().expect("the round scores two");
    assert_eq!(report.rules()[0].standing(), Standing::Checked);
    assert!(report.rules()[0].seen() > 0);
    assert_eq!((report.faults(), calls(&report)), (&[Injected::Redeliver][..], vec![]));

    let drawn = Verify::new(&draws())
        .commands([open])
        .answers::<Next>([Ok(Numbered { number: "7" })])
        .depth(1)
        .walks(0, 0)
        .reorder(false)
        .run()
        .expect("the point is taken once");
    assert_eq!(drawn.rules()[0].standing(), Standing::Checked);
    assert_eq!(calls(&drawn), [("Numbers", "next", "Draw")]);
}

/// Each call a policy repeated, as `(system, operation, policy)`.
fn calls(report: &Report) -> Vec<(&str, &str, &str)> {
    let calls = report.repeated().iter();
    calls
        .map(|call| (call.system.as_str(), call.operation.as_str(), call.policy.as_str()))
        .collect()
}
