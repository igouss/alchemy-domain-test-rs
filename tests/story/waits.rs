//! Runs that wait (upstream's describe of that name): a policy that reads a
//! view after the write it sent. The other three are beside the fixtures
//! they need: `tests/orders/calls.rs` (a policy waits on several calls at
//! once) and `tests/saga_runs.rs` (a saga's two activities at once, a saga
//! signalled while it waits on a call).

use super::*;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum TallyEvent {
    Tallied { total: i64 },
}

#[derive(Debug)]
pub struct Tallies;

impl Aggregate for Tallies {
    const NAME: &'static str = "Tallies";
    type State = i64;
    type Event = TallyEvent;
    type Commands = Tally;
    fn evolve(_: i64, TallyEvent::Tallied { total }: &TallyEvent, _: &Envelope<'_>) -> i64 {
        *total
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Tally {
    pub id: String,
}

impl Command for Tally {
    const NAME: &'static str = "Tally";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Tally> for Tallies {
    fn target(command: &Tally) -> String {
        command.id.clone()
    }
    fn decide(total: &i64, _: &Tally, _: &Cx<'_>) -> Result<Vec<TallyEvent>, Never> {
        Ok(vec![TallyEvent::Tallied { total: total + 1 }])
    }
    fn reply(_: &i64, _: &Tally) {}
}

#[derive(Debug)]
pub struct TallyTotals;

impl View for TallyTotals {
    const NAME: &'static str = "TallyTotals";
    type State = Total;
    type Event = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Tallies>();
    }
}

impl Folds<Tallies> for TallyTotals {
    fn fold(_: Total, fold: &Fold<'_, Tallies>) -> Total {
        let TallyEvent::Tallied { total } = fold.event;
        Total { total: *total }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum OrderEvent {
    OrderPlaced,
    OrderCounted { total: i64 },
}

#[derive(Debug)]
pub struct Order;

impl Aggregate for Order {
    const NAME: &'static str = "Order";
    type State = ();
    type Event = OrderEvent;
    type Commands = (PlaceOrder, RecordCount);
    fn evolve((): (), _: &OrderEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct PlaceOrder {
    pub id: String,
}

impl Command for PlaceOrder {
    const NAME: &'static str = "PlaceOrder";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<PlaceOrder> for Order {
    fn target(command: &PlaceOrder) -> String {
        command.id.clone()
    }
    fn decide((): &(), _: &PlaceOrder, _: &Cx<'_>) -> Result<Vec<OrderEvent>, Never> {
        Ok(vec![OrderEvent::OrderPlaced])
    }
    fn reply((): &(), _: &PlaceOrder) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct RecordCount {
    pub id: String,
    pub total: i64,
}

impl Command for RecordCount {
    const NAME: &'static str = "RecordCount";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<RecordCount> for Order {
    fn target(command: &RecordCount) -> String {
        command.id.clone()
    }
    fn decide((): &(), command: &RecordCount, _: &Cx<'_>) -> Result<Vec<OrderEvent>, Never> {
        Ok(vec![OrderEvent::OrderCounted { total: command.total }])
    }
    fn reply((): &(), _: &RecordCount) {}
}

/// Counts each order, and records on the order the total the view then shows.
pub struct CountOrders;

impl Policy for CountOrders {
    const NAME: &'static str = "CountOrders";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Order>();
    }
}

impl Reacts<Order> for CountOrders {
    fn reacts_to(event: &OrderEvent) -> bool {
        *event == OrderEvent::OrderPlaced
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Order>) {
        let _ = cx.send(Tally { id: "orders".into() }).await;
        let Some(Total { total }) = cx.view(TallyTotals, "orders") else {
            return;
        };
        let _ = cx.send(RecordCount { id: trigger.source.id().into(), total }).await;
    }
}

/// Upstream: Story.test.ts "a policy reads a view at least at the write it sent"
#[test]
#[story]
fn a_policy_reads_a_view_at_least_at_the_write_it_sent() {
    let shop = Model::builder("Shop")
        .aggregate(Tallies)
        .aggregate(Order)
        .view(TallyTotals)
        .policy(|_| CountOrders)
        .build()
        .expect("the shop is well defined");
    let (o1, orders) = (Order::at("o-1"), Tallies::at("orders"));
    Story::new()
        .when(PlaceOrder { id: "o-1" })
        .then(&o1, [OrderEvent::OrderPlaced])
        .then(&orders, [TallyEvent::Tallied { total: 1 }])
        .then(&o1, [OrderEvent::OrderCounted { total: 1 }])
        .view(TallyTotals, "orders", Total { total: 1 })
        .check_on(&InMemory::new(shop));
}
