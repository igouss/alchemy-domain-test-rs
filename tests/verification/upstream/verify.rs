//! Mirrors `test/Verify.test.ts`: what one verification finds, and the story it prints of each
//! rule broken.

use super::{
    AlreadyStarted, Chore, ChoreEvent, ChoreState, GiveUp, Reminder, Start, chores, standings,
    start,
};
use crate::printed::{failed_at, printed_stories};
use crate::snapshot::assert_snapshot;
use alchemy_domain_test::model::World;
use alchemy_domain_test::saga::Operation;
use alchemy_domain_test::story::StepKind;
use alchemy_domain_test::verify::{RuleId, RuleKind, Standing};
use alchemy_domain_test::view::Emitted;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Fold, Folds, Handles, InMemory, Message,
    Model, Policy, Reacts, Story, Timestamp, Trigger, Verify, View, act, rule, story,
};

/// Mirrors "a model that keeps its rules is verified, and its sequences run
/// on the real model". Every sequence here runs on the real model: there is
/// no reading of it to agree with.
#[test]
fn a_model_that_keeps_its_rules_is_verified() {
    let report = Verify::new(&chores())
        .commands([start()])
        .depth(1)
        .run()
        .expect("every chore ends dropped");
    assert_eq!(
        standings(&report),
        [(RuleId::new("Chores", "EveryChoreIsDropped"), RuleKind::Eventually, Standing::Checked)]
    );
    // One short sequence, then the 200 walks.
    assert_eq!(report.sequences(), 201);
    assert_eq!(report.rules()[0].seen(), 201);
}

// ------------------------------------------------------------ a shop (test/fixtures/Shop.model.ts)

/// An order of this much or more is reviewed, in cents.
const BIG: i64 = 100;

/// A score above this is risky (upstream's `risk > 0.5`, in percent).
const RISKY: i64 = 50;

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(super) enum OrderState {
    #[default]
    New,
    Placed {
        total: i64,
        held: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum OrderEvent {
    Placed { total: i64 },
    Held,
    Parked,
}

#[derive(Block)]
pub(super) struct Order;

impl Aggregate for Order {
    type State = OrderState;
    type Event = OrderEvent;
    type Commands = (Place, Hold, Park);
    fn evolve(order: OrderState, event: &OrderEvent, _: &Envelope<'_>) -> OrderState {
        match (event, order) {
            (OrderEvent::Placed { total }, _) => OrderState::Placed { total: *total, held: false },
            (OrderEvent::Held, OrderState::Placed { total, .. }) => {
                OrderState::Placed { total, held: true }
            }
            (_, order) => order,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct AlreadyPlaced;

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct NotPlaced;

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = AlreadyPlaced)]
pub(super) struct Place {
    pub id: String,
    pub total: i64,
}

impl Handles<Place> for Order {
    fn target(command: &Place) -> String {
        command.id.clone()
    }
    fn decide(
        order: &OrderState,
        command: &Place,
        _: &Cx<'_>,
    ) -> Result<Vec<OrderEvent>, AlreadyPlaced> {
        match order {
            OrderState::New => Ok(vec![OrderEvent::Placed { total: command.total }]),
            OrderState::Placed { .. } => Err(AlreadyPlaced),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = NotPlaced)]
pub(super) struct Hold {
    pub id: String,
}

impl Handles<Hold> for Order {
    fn target(command: &Hold) -> String {
        command.id.clone()
    }
    fn decide(order: &OrderState, _: &Hold, _: &Cx<'_>) -> Result<Vec<OrderEvent>, NotPlaced> {
        match order {
            OrderState::Placed { .. } => Ok(vec![OrderEvent::Held]),
            OrderState::New => Err(NotPlaced),
        }
    }
}

/// Set an order aside, because nobody could score it.
#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = NotPlaced)]
pub(super) struct Park {
    pub id: String,
}

impl Handles<Park> for Order {
    fn target(command: &Park) -> String {
        command.id.clone()
    }
    fn decide(order: &OrderState, _: &Park, _: &Cx<'_>) -> Result<Vec<OrderEvent>, NotPlaced> {
        match order {
            OrderState::Placed { .. } => Ok(vec![OrderEvent::Parked]),
            OrderState::New => Err(NotPlaced),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(super) struct SpendState {
    pub total: i64,
}

/// An order's total reached [`BIG`].
#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum SpendEvent {
    BigOrder { total: i64 },
}

/// What an order came to. It says so when the total is big.
#[derive(View)]
#[view(state = SpendState, event = SpendEvent, sources(Order))]
pub(super) struct Spend;

impl Folds<Order> for Spend {
    fn fold(spend: SpendState, fold: &Fold<'_, Order>) -> SpendState {
        match fold.event {
            OrderEvent::Placed { total } => SpendState { total: spend.total + total },
            _ => spend,
        }
    }
    fn emit(fold: &Fold<'_, Order>, _: &SpendState, after: &SpendState) -> Vec<SpendEvent> {
        match fold.event {
            OrderEvent::Placed { .. } if after.total >= BIG => {
                vec![SpendEvent::BigOrder { total: after.total }]
            }
            _ => Vec::new(),
        }
    }
}

/// Scores an order. It may be down.
#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct Score {
    pub order_id: String,
    pub total: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct Scored {
    pub risk: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct RiskUnavailable;

impl Operation for Score {
    const SYSTEM: &'static str = "Risk";
    const NAME: &'static str = "score";
    type Output = Scored;
    type Error = RiskUnavailable;
}

/// Whenever an order is big, score it: hold it when it is risky, park it
/// when the scorer is down.
#[derive(Policy)]
#[policy(sources(Emitted<Spend>))]
pub(super) struct Review;

impl Reacts<Emitted<Spend>> for Review {
    fn reacts_to(event: &SpendEvent) -> bool {
        matches!(event, SpendEvent::BigOrder { .. })
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Emitted<Spend>>) {
        let SpendEvent::BigOrder { total } = trigger.event;
        let id = trigger.source.id().to_string();
        let scored = cx.call(Score { order_id: id.clone(), total }).await;
        // An order that is not placed is left alone (upstream catches `NotPlaced`).
        match scored {
            Err(RiskUnavailable) => {
                let _ = cx.send(Park { id }).await;
            }
            Ok(Scored { risk }) if risk > RISKY => {
                let _ = cx.send(Hold { id }).await;
            }
            Ok(_) => {}
        }
    }
}

fn orders(shop: &World<'_>) -> impl Iterator<Item = (String, OrderState)> {
    (shop.instances(Order)).map(|(order, state)| (order.id().to_string(), state.clone()))
}

/// A shop that reviews its big orders. Two of its rules are true and two are
/// not: a big order can be placed, and a risky one is held.
fn shop() -> InMemory {
    let model = Model::builder("Shop")
        .aggregate(Order)
        .view(Spend)
        .policy(|_| Review)
        .invariant(
            "OnlyBigOrdersAreHeld",
            rule!(|shop| {
                orders(shop).all(|(_, order)| match order {
                    OrderState::Placed { total, held } => !held || total >= BIG,
                    OrderState::New => true,
                })
            }),
        )
        .invariant(
            "SpendIsTheTotal",
            rule!(|shop| {
                (shop.views(Spend)).all(|(key, spend)| {
                    orders(shop).any(|(id, order)| {
                    id == key
                        && matches!(order, OrderState::Placed { total, .. } if total == spend.total)
                })
                })
            }),
        )
        .invariant(
            "NoOrderIsBig",
            rule!(|shop| (shop.views(Spend)).all(|(_, spend)| spend.total < BIG)),
        )
        .invariant(
            "NoOrderIsHeld",
            rule!(|shop| {
                orders(shop)
                    .all(|(_, order)| !matches!(order, OrderState::Placed { held: true, .. }))
            }),
        )
        .build()
        .expect("the shop is well defined");
    InMemory::new(model).stub::<Score>()
}

/// Mirrors "a broken rule fails with the sequence as a story to paste into
/// a test". Upstream's solver picks Risk's score; here the answers are the
/// ones it can pick from: a low score, a high one, and the scorer down.
#[test]
#[story]
fn a_broken_rule_fails_with_the_sequence_as_a_story() {
    let not = Verify::new(&shop())
        .commands([act(Place { id: "A", total: 50 }), act(Place { id: "A", total: 100 })])
        .answers::<Score>([Ok(Scored { risk: 10 }), Ok(Scored { risk: 90 }), Err(RiskUnavailable)])
        .depth(1)
        .run()
        .expect_err("a big order is placed, and a risky one held");
    let rule = |name| RuleId::new("Shop", name);
    assert_eq!(
        standings(not.report()),
        [
            (rule("OnlyBigOrdersAreHeld"), RuleKind::ModelInvariant, Standing::Checked),
            (rule("SpendIsTheTotal"), RuleKind::ModelInvariant, Standing::Checked),
            (rule("NoOrderIsBig"), RuleKind::ModelInvariant, Standing::Broken),
            (rule("NoOrderIsHeld"), RuleKind::ModelInvariant, Standing::Broken),
        ]
    );
    // Each rule with the shortest sequence found that breaks it: the order
    // held is the one Risk scored high.
    assert_snapshot!("a_broken_rule_fails_with_the_sequence_as_a_story", not.message());
    // The story of NoOrderIsHeld, pasted: it writes itself back as it printed, Risk scores the
    // order high, and it fails on NoOrderIsHeld alone, though the order is big too.
    let pasted = Story::new()
        .when(Place { id: "A", total: 100 })
        .call(Score { order_id: "A", total: 100 })
        .succeed::<Score>(Scored { risk: 90 })
        .then(&Order::at("A"), [OrderEvent::Placed { total: 100 }, OrderEvent::Held])
        .holds_rule("Shop", "NoOrderIsHeld");
    assert_eq!(pasted.to_string(), printed_stories(not.message())[1]);
    let failure = pasted.outcome_on(&shop()).expect_err("the order is held");
    assert_eq!(failed_at(&failure), (5, StepKind::Holds, "Shop.NoOrderIsHeld"));
    assert_eq!(
        failure.reason(),
        "Holds: Shop.NoOrderIsHeld (model invariant) is broken after step 3: it does not hold with nothing left to react"
    );
}

/// Mirrors "a broken rule fails with the sequence as a story to paste into
/// a test", for a sequence that needs a command refused: the second `Start`
/// is refused, but it moves the clock, so the chore is nudged an hour late
/// and dropped an hour late.
#[test]
#[story]
fn a_command_refused_on_the_way_prints_with_its_rejection() {
    let model = Model::builder("Chores")
        .aggregate(Chore)
        .policy(|_| Reminder)
        .policy(|_| GiveUp)
        .invariant(
            "NoChoreIsDroppedAnHourLate",
            rule!(|chores| {
                chores.now() != Timestamp::parse("2026-01-02T02:00:00Z").expect("a time")
                    || !(chores.instances(Chore)).any(|(_, chore)| *chore == ChoreState::Dropped)
            }),
        )
        .build()
        .expect("the chores are well defined");
    let two = Timestamp::parse("2026-01-01T02:00:00Z").expect("a time");
    let chores = InMemory::new(model);
    let not = Verify::new(&chores)
        .commands([act(Start { id: "c-1" }), act(Start { id: "c-1" }).at(two)])
        .depth(2)
        .walks(0, 0)
        .run()
        .expect_err("a chore started at once and nudged at two is dropped an hour late");
    assert_snapshot!("a_command_refused_on_the_way_prints_with_its_rejection", not.message());
    // Pasted, it writes itself back as it printed, and fails on the rule: dropped an hour late.
    let pasted = Story::new()
        .when(Start { id: "c-1" })
        .then(&Chore::at("c-1"), [ChoreEvent::Started])
        .clock("2026-01-01T02:00:00.000Z")
        .then(&Chore::at("c-1"), [ChoreEvent::Nudged])
        .when(Start { id: "c-1" })
        .rejected(AlreadyStarted)
        .clock("2026-01-02T02:00:00.000Z")
        .then(&Chore::at("c-1"), [ChoreEvent::Dropped])
        .holds_rule("Chores", "NoChoreIsDroppedAnHourLate");
    assert_eq!([pasted.to_string()], printed_stories(not.message()).as_slice());
    let failure = pasted.outcome_on(&chores).expect_err("the chore is dropped an hour late");
    assert_eq!(failed_at(&failure), (9, StepKind::Holds, "Chores.NoChoreIsDroppedAnHourLate"));
    assert_eq!(
        failure.reason(),
        "Holds: Chores.NoChoreIsDroppedAnHourLate (model invariant) is broken after step 7: it does not hold with nothing left to react"
    );
}
