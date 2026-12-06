//! Mirrors `test/Verify.test.ts`: what one verification finds, and the
//! story it prints of each rule broken. Its tests that prove an aggregate
//! are in `prove/tests/upstream/verify.rs`.

use super::{chores, standings, start};
use alchemy_domain_test::model::World;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::{RuleId, RuleKind, Standing};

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
        [(
            RuleId::new("Chores", "EveryChoreIsDropped"),
            RuleKind::Eventually,
            Standing::Checked
        )]
    );
    // One short sequence, then the 200 walks.
    assert_eq!(report.sequences, 201);
    assert_eq!(report.rules[0].seen, 201);
}

// ------------------------------------------------------------ a shop (test/fixtures/Shop.model.ts)

/// An order of this much or more is reviewed, in cents.
const BIG: i64 = 100;

/// A score above this is risky (upstream's `risk > 0.5`, in percent).
const RISKY: i64 = 50;

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub enum OrderState {
    #[default]
    New,
    Placed {
        total: i64,
        held: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum OrderEvent {
    Placed { total: i64 },
    Held,
    Parked,
}

pub struct Order;

impl Aggregate for Order {
    const NAME: &'static str = "Order";
    type State = OrderState;
    type Event = OrderEvent;
    type Commands = (Place, Hold, Park);
    fn evolve(order: OrderState, event: &OrderEvent, _: &Envelope<'_>) -> OrderState {
        match (event, order) {
            (OrderEvent::Placed { total }, _) => OrderState::Placed {
                total: *total,
                held: false,
            },
            (OrderEvent::Held, OrderState::Placed { total, .. }) => {
                OrderState::Placed { total, held: true }
            }
            (_, order) => order,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct AlreadyPlaced;

#[derive(Clone, Debug, PartialEq, Message)]
pub struct NotPlaced;

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Place {
    pub id: String,
    pub total: i64,
}

impl Command for Place {
    const NAME: &'static str = "Place";
    type Rejection = AlreadyPlaced;
    type Reply = ();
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
            OrderState::New => Ok(vec![OrderEvent::Placed {
                total: command.total,
            }]),
            OrderState::Placed { .. } => Err(AlreadyPlaced),
        }
    }
    fn reply(_: &OrderState, _: &Place) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Hold {
    pub id: String,
}

impl Command for Hold {
    const NAME: &'static str = "Hold";
    type Rejection = NotPlaced;
    type Reply = ();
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
    fn reply(_: &OrderState, _: &Hold) {}
}

/// Set an order aside, because nobody could score it.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Park {
    pub id: String,
}

impl Command for Park {
    const NAME: &'static str = "Park";
    type Rejection = NotPlaced;
    type Reply = ();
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
    fn reply(_: &OrderState, _: &Park) {}
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct SpendState {
    pub total: i64,
}

/// An order's total reached [`BIG`].
#[derive(Clone, Debug, PartialEq, Message)]
pub enum SpendEvent {
    BigOrder { total: i64 },
}

/// What an order came to. It says so when the total is big.
pub struct Spend;

impl View for Spend {
    const NAME: &'static str = "Spend";
    type State = SpendState;
    type Event = SpendEvent;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Order>();
    }
}

impl Folds<Order> for Spend {
    fn fold(spend: SpendState, fold: &Fold<'_, Order>) -> SpendState {
        match fold.event {
            OrderEvent::Placed { total } => SpendState {
                total: spend.total + total,
            },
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
pub struct Score {
    pub order_id: String,
    pub total: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Scored {
    pub risk: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct RiskUnavailable;

impl Operation for Score {
    const SYSTEM: &'static str = "Risk";
    const NAME: &'static str = "score";
    type Output = Scored;
    type Error = RiskUnavailable;
}

/// Whenever an order is big, score it: hold it when it is risky, park it
/// when the scorer is down.
#[derive(Default)]
pub struct Review;

impl Policy for Review {
    const NAME: &'static str = "Review";
    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Emitted<Spend>>();
    }
}

impl Reacts<Emitted<Spend>> for Review {
    fn reacts_to(event: &SpendEvent) -> bool {
        matches!(event, SpendEvent::BigOrder { .. })
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Emitted<Spend>>) {
        let SpendEvent::BigOrder { total } = trigger.event;
        let id = trigger.source.id().to_string();
        let scored = cx
            .call(Score {
                order_id: id.clone(),
                total,
            })
            .await;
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
    (shop.instances::<Order>()).map(|(order, state)| (order.id().to_string(), state.clone()))
}

/// A shop that reviews its big orders. Two of its rules are true and two are
/// not: a big order can be placed, and a risky one is held.
fn shop() -> Story {
    let model = Model::builder("Shop")
        .aggregate::<Order>()
        .view::<Spend>()
        .policy::<Review>()
        .invariant("OnlyBigOrdersAreHeld", |shop| {
            orders(shop).all(|(_, order)| match order {
                OrderState::Placed { total, held } => !held || total >= BIG,
                OrderState::New => true,
            })
        })
        .invariant("SpendIsTheTotal", |shop| {
            (shop.views::<Spend>()).all(|(key, spend)| {
                orders(shop).any(|(id, order)| {
                    id == key
                        && matches!(order, OrderState::Placed { total, .. } if total == spend.total)
                })
            })
        })
        .invariant("NoOrderIsBig", |shop| {
            (shop.views::<Spend>()).all(|(_, spend)| spend.total < BIG)
        })
        .invariant("NoOrderIsHeld", |shop| {
            orders(shop).all(|(_, order)| !matches!(order, OrderState::Placed { held: true, .. }))
        })
        .build()
        .expect("the shop is well defined");
    Story::new(model).stub::<Score>()
}

/// Mirrors "a broken rule fails with the sequence as a story to paste into
/// a test". Upstream's solver picks Risk's score; here the answers are the
/// ones it can pick from: a low score, a high one, and the scorer down.
#[test]
fn a_broken_rule_fails_with_the_sequence_as_a_story() {
    let not = Verify::new(&shop())
        .commands([
            act(Place {
                id: "A".into(),
                total: 50,
            }),
            act(Place {
                id: "A".into(),
                total: 100,
            }),
        ])
        .answers::<Score>([
            Ok(Scored { risk: 10 }),
            Ok(Scored { risk: 90 }),
            Err(RiskUnavailable),
        ])
        .depth(1)
        .run()
        .expect_err("a big order is placed, and a risky one held");
    let rule = |name| RuleId::new("Shop", name);
    assert_eq!(
        standings(&not.report),
        [
            (
                rule("OnlyBigOrdersAreHeld"),
                RuleKind::ModelInvariant,
                Standing::Checked
            ),
            (
                rule("SpendIsTheTotal"),
                RuleKind::ModelInvariant,
                Standing::Checked
            ),
            (
                rule("NoOrderIsBig"),
                RuleKind::ModelInvariant,
                Standing::Broken
            ),
            (
                rule("NoOrderIsHeld"),
                RuleKind::ModelInvariant,
                Standing::Broken
            ),
        ]
    );
    // Each rule with the shortest sequence found that breaks it: the order
    // held is the one Risk scored high.
    assert_eq!(
        not.message,
        [
            "Shop.NoOrderIsBig (model invariant) is broken: it does not hold with nothing left to react",
            "  The sequence that breaks it, as a story:",
            "    story.scenario()",
            "        .when(Place { id: \"A\", total: 100 })",
            "        .call::<Score>(|op| *op == Score { order_id: \"A\", total: 100 })",
            "        .succeed::<Score>(Scored { risk: 10 })",
            "Shop.NoOrderIsHeld (model invariant) is broken: it does not hold with nothing left to react",
            "  The sequence that breaks it, as a story:",
            "    story.scenario()",
            "        .when(Place { id: \"A\", total: 100 })",
            "        .call::<Score>(|op| *op == Score { order_id: \"A\", total: 100 })",
            "        .succeed::<Score>(Scored { risk: 90 })",
            "",
            "  ✓ Shop.OnlyBigOrdersAreHeld (model invariant): checked, looked at 2404 times",
            "  ✓ Shop.SpendIsTheTotal (model invariant): checked, looked at 2404 times",
            "  ✗ Shop.NoOrderIsBig (model invariant): broken, looked at 2404 times",
            "  ✗ Shop.NoOrderIsHeld (model invariant): broken, looked at 2404 times",
            "  204 sequences run",
        ]
        .join("\n")
    );
}
