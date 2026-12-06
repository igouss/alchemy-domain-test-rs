//! Invariants enforced as commands commit (`Story::enforce_invariants`,
//! `HostBuilder::enforce_invariants`): off by default, as upstream's; on, a
//! command whose events would break an invariant commits nothing and is a
//! defect, whoever sends it. The `Purses` model the topics share is here:
//! purses whose `Spend` and `MoveMoney` never check the balance, so only
//! the invariant stands between them and a negative one.

mod dynamic;
mod hosts;
mod stories;
mod verifying;

use alchemy_domain_test::prelude::*;

// ------------------------------------------------------------ purses

#[derive(Clone, Debug, PartialEq, Message)]
pub enum PurseEvent {
    Filled { amount: i64 },
    Spent { amount: i64 },
    MovedOut { to: String, amount: i64 },
    MovedIn { from: String, amount: i64 },
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Balance {
    pub balance: i64,
}

#[derive(Debug)]
pub struct Purse;

impl Aggregate for Purse {
    const NAME: &'static str = "Purse";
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
        vec![Invariant::new("NeverNegative", |purse| purse.balance >= 0)]
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Fill {
    pub purse: String,
    pub amount: i64,
}

impl Command for Fill {
    const NAME: &'static str = "Fill";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Fill> for Purse {
    fn target(command: &Fill) -> String {
        command.purse.clone()
    }
    fn decide(_: &Balance, command: &Fill, _: &Cx<'_>) -> Result<Vec<PurseEvent>, Never> {
        Ok(vec![PurseEvent::Filled {
            amount: command.amount,
        }])
    }
    fn reply(_: &Balance, _: &Fill) {}
}

/// Spends what it is told to, whatever the purse holds.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Spend {
    pub purse: String,
    pub amount: i64,
}

impl Command for Spend {
    const NAME: &'static str = "Spend";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Spend> for Purse {
    fn target(command: &Spend) -> String {
        command.purse.clone()
    }
    fn decide(_: &Balance, command: &Spend, _: &Cx<'_>) -> Result<Vec<PurseEvent>, Never> {
        Ok(vec![PurseEvent::Spent {
            amount: command.amount,
        }])
    }
    fn reply(_: &Balance, _: &Spend) {}
}

// ------------------------------------------------------------ moving money

/// Moves money from one purse to another, whatever the first holds.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct MoveMoney {
    pub from: String,
    pub to: String,
    pub amount: i64,
}

impl Command for MoveMoney {
    const NAME: &'static str = "MoveMoney";
    type Rejection = Never;
    type Reply = ();
}

#[derive(Debug)]
pub struct Move;

impl Decision for Move {
    const NAME: &'static str = "Move";
    type Command = MoveMoney;
    type Reads = (Slot<Purse>, Slot<Purse>);
    fn reads(command: &MoveMoney) -> (String, String) {
        (command.from.clone(), command.to.clone())
    }
    fn decide((from, to): &mut Self::Reads, command: &MoveMoney, _: &Cx<'_>) -> Result<(), Never> {
        from.record(PurseEvent::MovedOut {
            to: command.to.clone(),
            amount: command.amount,
        });
        to.record(PurseEvent::MovedIn {
            from: command.from.clone(),
            amount: command.amount,
        });
        Ok(())
    }
    fn reply(_: &Self::Reads, _: &MoveMoney) {}
}

// ------------------------------------------------------------ orders

#[derive(Clone, Debug, PartialEq, Message)]
pub enum OrderEvent {
    OrderPlaced { purse: String, price: i64 },
}

#[derive(Debug)]
pub struct Order;

impl Aggregate for Order {
    const NAME: &'static str = "Order";
    type State = ();
    type Event = OrderEvent;
    type Commands = PlaceOrder;
    fn evolve((): (), _: &OrderEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct PlaceOrder {
    pub order: String,
    pub purse: String,
    pub price: i64,
}

impl Command for PlaceOrder {
    const NAME: &'static str = "PlaceOrder";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<PlaceOrder> for Order {
    fn target(command: &PlaceOrder) -> String {
        command.order.clone()
    }
    fn decide((): &(), command: &PlaceOrder, _: &Cx<'_>) -> Result<Vec<OrderEvent>, Never> {
        Ok(vec![OrderEvent::OrderPlaced {
            purse: command.purse.clone(),
            price: command.price,
        }])
    }
    fn reply((): &(), _: &PlaceOrder) {}
}

/// Whenever an order is placed, spend its price from its purse.
#[derive(Debug, Default)]
pub struct Billing;

impl Policy for Billing {
    const NAME: &'static str = "Billing";
    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Order>();
    }
}

impl Reacts<Order> for Billing {
    fn reacts_to(_: &OrderEvent) -> bool {
        true
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Order>) {
        let OrderEvent::OrderPlaced { purse, price } = trigger.event;
        let Ok(_) = cx
            .send(Spend {
                purse,
                amount: price,
            })
            .await;
    }
}

fn purses() -> Model {
    Model::builder("Purses")
        .aggregate::<Purse>()
        .aggregate::<Order>()
        .decision::<Move>()
        .policy::<Billing>()
        .build()
        .expect("the purses are well defined")
}

fn filled(amount: i64) -> PurseEvent {
    PurseEvent::Filled { amount }
}

fn spent(amount: i64) -> PurseEvent {
    PurseEvent::Spent { amount }
}

fn spend(purse: &str, amount: i64) -> Spend {
    Spend {
        purse: purse.to_string(),
        amount,
    }
}
