//! A story carries what its last `provide` gave it, as its type says: one request context, a
//! tuple of them, or a value of the application's that carries several.

use super::Operator;
use crate::printed::{failed_at, printed_stories};
use crate::snapshot::assert_snapshot;
use alchemy_domain_test::aggregate::Transition;
use alchemy_domain_test::context::{Carrier, Carries};
use alchemy_domain_test::query::{Answers, Ask, Query};
use alchemy_domain_test::story::StepKind;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Exit, Handles, InMemory, Message, Model,
    RequestContext, Story, Verify, act, rule, story,
};
use std::convert::Infallible;

/// Where an operator works from: a second request context.
#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct Desk(pub String);

impl RequestContext for Desk {}

/// An operator at a desk: what a story provides to carry both.
#[derive(Debug)]
struct Shift {
    operator: Operator,
    desk: Desk,
}

impl Carrier for Shift {}

impl Carries<Operator> for Shift {
    fn carried(&self) -> Operator {
        self.operator.clone()
    }
}

impl Carries<Desk> for Shift {
    fn carried(&self) -> Desk {
        self.desk.clone()
    }
}

/// A ledger an operator signs at a desk, and only ever at one desk.
#[derive(Debug, Block)]
pub(super) struct Ledger;

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(super) struct SignedAt {
    pub desk: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum LedgerEvent {
    Signed { by: String, at: String },
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(context = (Operator, Desk))]
pub(super) struct Sign;

impl Aggregate for Ledger {
    type State = SignedAt;
    type Event = LedgerEvent;
    type Commands = Sign;
    fn evolve(_: SignedAt, event: &LedgerEvent, _: &Envelope<'_>) -> SignedAt {
        let LedgerEvent::Signed { at, .. } = event;
        SignedAt { desk: Some(at.clone()) }
    }
    fn transitions() -> Vec<Transition<Self>> {
        vec![Transition::new(
            "OneDeskSignsIt",
            rule!(|step| { step.before().desk.is_none() || step.after() == step.before() }),
        )]
    }
}

impl Handles<Sign> for Ledger {
    fn target(_: &Sign) -> String {
        "l-1".to_string()
    }
    fn decide(
        _: &SignedAt,
        _: &Sign,
        cx: &Cx<'_, (Operator, Desk)>,
    ) -> Result<Vec<LedgerEvent>, Infallible> {
        let (Operator(by), Desk(at)) = cx.context();
        Ok(vec![LedgerEvent::Signed { by: by.clone(), at: at.clone() }])
    }
}

/// Which desk asks: a query that declares only the desk.
#[derive(Debug, Query)]
#[query(output = String, context = Desk)]
pub(super) struct WhichDesk;

impl Answers<WhichDesk> for WhichDesk {
    fn answer(&self, (): &(), ask: &Ask<'_, Desk>) -> Exit<String, Infallible> {
        Exit::Success(ask.context().0.clone())
    }
}

fn ledgers() -> InMemory {
    InMemory::new(
        Model::builder("Ledgers")
            .aggregate(Ledger)
            .query(WhichDesk, |_| WhichDesk)
            .build()
            .unwrap(),
    )
}

fn shift(operator: &str, desk: &str) -> Shift {
    Shift { operator: Operator(operator.to_string()), desk: Desk(desk.to_string()) }
}

/// A story that needs two request contexts provides one value that carries both: a command that
/// declares both reads each, and a query that declares one reads it.
#[test]
#[story]
fn a_value_that_carries_two_contexts_gives_each_to_what_declares_it() {
    Story::new()
        .provide(shift("sam", "front"))
        .when(Sign)
        .then(&Ledger::at("l-1"), [LedgerEvent::Signed { by: "sam", at: "front" }])
        .query(WhichDesk, (), "front".to_string())
        .provide(Desk("back".to_string()))
        .query(WhichDesk, (), "back".to_string())
        .check_on(&ledgers());
}

/// A check's probe carries what the story carries, as the story's own steps do: a query it asks
/// that declares a part of a value that carries several is asked with that part.
#[test]
#[story]
fn a_check_asks_a_query_with_the_part_it_declares_of_what_the_story_carries() {
    Story::new()
        .provide(shift("sam", "front"))
        .holds("AtTheFrontDesk", async |probe| {
            let desk = probe.query(WhichDesk, ()).await?;
            if desk == "front" { Ok(()) } else { Err(format!("asked at {desk}").into()) }
        })
        .check_on(&ledgers());
}

/// A story provides two request contexts as one value, their tuple: a command that declares both
/// reads each. A tuple carries itself alone: a query that declares one of them needs it
/// provided, or a value that carries each.
#[test]
#[story]
fn a_tuple_of_contexts_gives_both_to_what_declares_both() {
    Story::new()
        .provide((Operator("sam"), Desk("front")))
        .when(Sign)
        .then(&Ledger::at("l-1"), [LedgerEvent::Signed { by: "sam", at: "front" }])
        .check_on(&ledgers());
}

/// `Verify` sends a command that declares two request contexts with a value of each, and the
/// story it prints provides both as one value, their tuple, where either changes: pasted, it
/// writes itself back as it printed, and breaks the rule again.
#[test]
#[story]
fn verify_provides_a_command_its_two_contexts_as_one_value() {
    let not = Verify::new(&ledgers())
        .commands([act(Sign)])
        .provide(Operator("sam"))
        .provide(Desk("front"))
        .provide(Desk("back"))
        .walks(0, 0)
        .run()
        .expect_err("sam signs it at the back desk after the front");
    assert_snapshot!("verify_provides_a_command_its_two_contexts_as_one_value", not.message());
    let pasted = Story::new()
        .provide((Operator("sam"), Desk("front")))
        .when(Sign)
        .then(&Ledger::at("l-1"), [LedgerEvent::Signed { by: "sam", at: "front" }])
        .provide((Operator("sam"), Desk("back")))
        .when(Sign)
        .then(&Ledger::at("l-1"), [LedgerEvent::Signed { by: "sam", at: "back" }])
        .holds_rule("Ledger", "OneDeskSignsIt");
    assert_eq!([pasted.to_string()], printed_stories(not.message()).as_slice());
    let failure =
        pasted.outcome_on(&ledgers()).expect_err("the back desk signs it after the front");
    assert_eq!(failed_at(&failure), (7, StepKind::Holds, "Ledger.OneDeskSignsIt"));
    assert_eq!(
        failure.reason(),
        "Holds: Ledger.OneDeskSignsIt (transition) is broken after step 5: Sign went from Ledger/l-1 SignedAt { desk: Some(\"front\") } to Ledger/l-1 SignedAt { desk: Some(\"back\") }"
    );
}
