//! Invariants enforced as commands commit: off by default, as upstream's; on, a breaking command
//! commits nothing and is a defect. The `Purses` model the topics share is here.

mod hosts;
mod stories;
mod verifying;

use alchemy_domain_test::decision::{Decision, Slot};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Handles, Invariant, Message, Model, Policy,
    Reacts, Trigger, rule,
};
use std::convert::Infallible;

// ------------------------------------------------------------ purses

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum PurseEvent {
    Filled { amount: i64 },
    Spent { amount: i64 },
    MovedOut { to: String, amount: i64 },
    MovedIn { from: String, amount: i64 },
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(crate) struct Balance {
    pub balance: i64,
}

#[derive(Debug, Block)]
pub(crate) struct Purse;

impl Aggregate for Purse {
    type State = Balance;
    type Event = PurseEvent;
    type Commands = (Fill, Spend);
    fn evolve(purse: Balance, event: &PurseEvent, _: &Envelope<'_>) -> Balance {
        let balance = match event {
            PurseEvent::Filled { amount } | PurseEvent::MovedIn { amount, .. } => {
                purse.balance + amount
            }
            PurseEvent::Spent { amount } | PurseEvent::MovedOut { amount, .. } => {
                purse.balance - amount
            }
        };
        Balance { balance }
    }
    fn invariants() -> Vec<Invariant<Balance>> {
        vec![Invariant::new("NeverNegative", rule!(|purse| purse.balance >= 0))]
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct Fill {
    pub purse: String,
    pub amount: i64,
}

impl Handles<Fill> for Purse {
    fn target(command: &Fill) -> String {
        command.purse.clone()
    }
    fn decide(_: &Balance, command: &Fill, _: &Cx<'_>) -> Result<Vec<PurseEvent>, Infallible> {
        Ok(vec![PurseEvent::Filled { amount: command.amount }])
    }
    fn reply(_: &Balance, _: &Fill) {}
}

/// Spends what it is told to, whatever the purse holds.
#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct Spend {
    pub purse: String,
    pub amount: i64,
}

impl Handles<Spend> for Purse {
    fn target(command: &Spend) -> String {
        command.purse.clone()
    }
    fn decide(_: &Balance, command: &Spend, _: &Cx<'_>) -> Result<Vec<PurseEvent>, Infallible> {
        Ok(vec![PurseEvent::Spent { amount: command.amount }])
    }
    fn reply(_: &Balance, _: &Spend) {}
}

// ------------------------------------------------------------ moving money

/// Moves money from one purse to another, whatever the first holds.
#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct MoveMoney {
    pub from: String,
    pub to: String,
    pub amount: i64,
}

#[derive(Debug)]
pub(crate) struct Move;

impl Decision for Move {
    type Command = MoveMoney;
    type Reads = (Slot<Purse>, Slot<Purse>);
    fn reads(command: &MoveMoney) -> (String, String) {
        (command.from.clone(), command.to.clone())
    }
    fn decide(
        (from, to): &mut Self::Reads,
        command: &MoveMoney,
        _: &Cx<'_>,
    ) -> Result<(), Infallible> {
        from.record(PurseEvent::MovedOut { to: command.to.clone(), amount: command.amount });
        to.record(PurseEvent::MovedIn { from: command.from.clone(), amount: command.amount });
        Ok(())
    }
    fn reply(_: &Self::Reads, _: &MoveMoney) {}
}

// ------------------------------------------------------------ orders

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum OrderEvent {
    OrderPlaced { purse: String, price: i64 },
}

#[derive(Debug, Block)]
pub(crate) struct Order;

impl Aggregate for Order {
    type State = ();
    type Event = OrderEvent;
    type Commands = PlaceOrder;
    fn evolve((): (), _: &OrderEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct PlaceOrder {
    pub order: String,
    pub purse: String,
    pub price: i64,
}

impl Handles<PlaceOrder> for Order {
    fn target(command: &PlaceOrder) -> String {
        command.order.clone()
    }
    fn decide((): &(), command: &PlaceOrder, _: &Cx<'_>) -> Result<Vec<OrderEvent>, Infallible> {
        Ok(vec![OrderEvent::OrderPlaced { purse: command.purse.clone(), price: command.price }])
    }
    fn reply((): &(), _: &PlaceOrder) {}
}

/// Whenever an order is placed, spend its price from its purse.
#[derive(Debug, Policy)]
#[policy(sources(Order))]
pub(crate) struct Billing;

impl Reacts<Order> for Billing {
    fn reacts_to(_: &OrderEvent) -> bool {
        true
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Order>) {
        let OrderEvent::OrderPlaced { purse, price } = trigger.event;
        let Ok(_) = cx.send(Spend { purse, amount: price }).await;
    }
}

fn purses() -> Model {
    Model::builder("Purses")
        .aggregate(Purse)
        .aggregate(Order)
        .decision(Move)
        .policy(|_| Billing)
        .build()
        .expect("the purses are well defined")
}
