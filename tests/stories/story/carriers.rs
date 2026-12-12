//! A story carries what its last `provide` gave it, as its type says: one request context, or a
//! value of the application's that carries several.

use super::Operator;
use alchemy_domain_test::context::{Carrier, Carries};
use alchemy_domain_test::model::Services;
use alchemy_domain_test::prelude::*;
use std::rc::Rc;

/// Where an operator works from: a second request context.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Desk(pub String);

impl RequestContext for Desk {}

/// An operator at a desk: what a story provides to carry both.
#[derive(Debug)]
struct Shift {
    operator: Operator,
    desk: Desk,
}

impl Carrier for Shift {
    fn provide(self: Rc<Self>, services: Services) -> Services {
        services.with(self.operator.clone()).with(self.desk.clone())
    }
}

impl Carries<Operator> for Shift {}
impl Carries<Desk> for Shift {}

/// A ledger an operator signs at a desk.
#[derive(Debug, Block)]
pub struct Ledger;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum LedgerEvent {
    Signed { by: String, at: String },
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(context = (Operator, Desk))]
pub struct Sign;

impl Aggregate for Ledger {
    type State = ();
    type Event = LedgerEvent;
    type Commands = Sign;
    fn evolve((): (), _: &LedgerEvent, _: &Envelope<'_>) {}
}

impl Handles<Sign> for Ledger {
    fn target(_: &Sign) -> String {
        "l-1".to_string()
    }
    fn decide((): &(), _: &Sign, cx: &Cx<'_, (Operator, Desk)>) -> Result<Vec<LedgerEvent>, Never> {
        let (Operator(by), Desk(at)) = cx.context();
        Ok(vec![LedgerEvent::Signed { by: by.clone(), at: at.clone() }])
    }
    fn reply((): &(), _: &Sign) {}
}

/// Which desk asks: a query that declares only the desk.
#[derive(Debug, Query)]
#[query(output = String, context = Desk)]
pub struct WhichDesk;

impl Answers<WhichDesk> for WhichDesk {
    fn answer(&self, (): &(), ask: &Ask<'_, Desk>) -> Exit<String, Never> {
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

/// A `provide` replaces what the story carried as it runs, as in its type: a check that asks
/// what the story no longer carries (which no type refuses: it reads through a probe) dies.
#[test]
#[story]
fn a_provide_replaces_what_the_story_carried_as_it_runs() {
    let failed = Story::new()
        .provide(Desk("front".to_string()))
        .provide(Operator("sam".to_string()))
        .holds("AnyDesk", async |probe| {
            probe.query(WhichDesk, ()).await?;
            Ok(())
        })
        .outcome_on(&ledgers())
        .expect_err("the desk is no longer carried");
    assert_eq!(failed.step(), 3);
    assert_eq!(
        failed.reason(),
        "Holds: AnyDesk asked a query that died: WhichDesk needs the request context Desk, and was asked without it"
    );
}
