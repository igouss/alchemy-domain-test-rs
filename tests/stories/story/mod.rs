//! Upstream's story tests (Story.test.ts): the counter model they share is here, with its views
//! keyed two ways and the policies that cap and remind.

mod calls;
mod clock;
mod real_calls;
mod reports;
mod services;
mod several_errors;
mod steps;
mod waits;

use alchemy_domain_test::effects::Due;
use alchemy_domain_test::prelude::*;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum CounterEvent {
    Incremented { by: i64, total: i64 },
    Capped,
    WasReset { by: String },
    Reminded,
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct CounterState {
    pub total: i64,
    pub capped: bool,
}

#[derive(Debug)]
pub struct Counter;

impl Aggregate for Counter {
    const NAME: &'static str = "Counter";
    type State = CounterState;
    type Event = CounterEvent;
    type Commands = (Increment, Cap, ResetCounter, Remind);
    fn evolve(state: CounterState, event: &CounterEvent, _: &Envelope<'_>) -> CounterState {
        match event {
            CounterEvent::Incremented { total, .. } => CounterState { total: *total, ..state },
            CounterEvent::Capped => CounterState { capped: true, ..state },
            CounterEvent::WasReset { .. } => CounterState { total: 0, ..state },
            CounterEvent::Reminded => state,
        }
    }
}

/// What `Increment` and `ResetCounter` reply, and what `Totals` keeps.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Total {
    pub total: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Increment {
    pub id: String,
    pub by: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct TooBig {
    pub max: i64,
}

impl Command for Increment {
    const NAME: &'static str = "Increment";
    type Rejection = TooBig;
    type Reply = Total;
    type Context = ();
}

impl Handles<Increment> for Counter {
    fn target(command: &Increment) -> String {
        command.id.clone()
    }
    fn decide(
        counter: &CounterState,
        command: &Increment,
        _: &Cx<'_>,
    ) -> Result<Vec<CounterEvent>, TooBig> {
        if command.by > 10 {
            return Err(TooBig { max: 10 });
        }
        Ok(vec![CounterEvent::Incremented { by: command.by, total: counter.total + command.by }])
    }
    fn reply(counter: &CounterState, _: &Increment) -> Total {
        Total { total: counter.total }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Cap {
    pub id: String,
}

impl Command for Cap {
    const NAME: &'static str = "Cap";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}

impl Handles<Cap> for Counter {
    fn target(command: &Cap) -> String {
        command.id.clone()
    }
    fn decide(counter: &CounterState, _: &Cap, _: &Cx<'_>) -> Result<Vec<CounterEvent>, Never> {
        Ok(if counter.capped { vec![] } else { vec![CounterEvent::Capped] })
    }
    fn reply(_: &CounterState, _: &Cap) {}
}

/// Who is operating a counter: provided as a session middleware would, read by `decide`.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Operator(pub String);

impl RequestContext for Operator {}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct NotAnOperator;

#[derive(Clone, Debug, PartialEq, Message)]
pub struct ResetCounter {
    pub id: String,
}

impl Command for ResetCounter {
    const NAME: &'static str = "ResetCounter";
    type Rejection = NotAnOperator;
    type Reply = Total;
    type Context = Operator;
}

impl Handles<ResetCounter> for Counter {
    fn target(command: &ResetCounter) -> String {
        command.id.clone()
    }
    fn decide(
        _: &CounterState,
        _: &ResetCounter,
        cx: &Cx<'_, Operator>,
    ) -> Result<Vec<CounterEvent>, NotAnOperator> {
        match cx.context() {
            Operator(by) if by != "guest" => Ok(vec![CounterEvent::WasReset { by: by.clone() }]),
            _ => Err(NotAnOperator),
        }
    }
    fn reply(counter: &CounterState, _: &ResetCounter) -> Total {
        Total { total: counter.total }
    }
}

/// Never rejects, so it can be scheduled.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Remind {
    pub id: String,
}

impl Command for Remind {
    const NAME: &'static str = "Remind";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}

impl Handles<Remind> for Counter {
    fn target(command: &Remind) -> String {
        command.id.clone()
    }
    fn decide(counter: &CounterState, _: &Remind, _: &Cx<'_>) -> Result<Vec<CounterEvent>, Never> {
        Ok(if counter.capped { vec![CounterEvent::Reminded] } else { vec![] })
    }
    fn reply(_: &CounterState, _: &Remind) {}
}

#[derive(Debug)]
pub struct Totals;

impl View for Totals {
    const NAME: &'static str = "Totals";
    type State = Total;
    type Event = Never;
    type Context = ();
    type Rejection = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Counter>();
    }
}

impl Folds<Counter> for Totals {
    fn fold(totals: Total, fold: &Fold<'_, Counter>) -> Total {
        match fold.event {
            CounterEvent::Incremented { total, .. } => Total { total: *total },
            CounterEvent::WasReset { .. } => Total { total: 0 },
            _ => totals,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Logged {
    pub by: i64,
}

/// A view without state that maps events.
#[derive(Debug)]
pub struct History;

impl View for History {
    const NAME: &'static str = "History";
    type State = ();
    type Event = Logged;
    type Context = ();
    type Rejection = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Counter>();
    }
}

impl Folds<Counter> for History {
    fn emit(fold: &Fold<'_, Counter>, (): &(), (): &()) -> Vec<Logged> {
        match fold.event {
            CounterEvent::Incremented { by, .. } => vec![Logged { by: *by }],
            _ => vec![],
        }
    }
}

// Moves between counters exercise named routes, view-to-view state and a
// policy listening to a view.

#[derive(Clone, Debug, PartialEq, Message)]
pub enum MoveEvent {
    Moved { from: String, to: String, amount: i64 },
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct MakeMove {
    pub id: String,
    pub from: String,
    pub to: String,
    pub amount: i64,
}

#[derive(Debug)]
pub struct Move;

impl Aggregate for Move {
    const NAME: &'static str = "Move";
    type State = ();
    type Event = MoveEvent;
    type Commands = MakeMove;
    fn evolve((): (), _: &MoveEvent, _: &Envelope<'_>) {}
}

impl Command for MakeMove {
    const NAME: &'static str = "MakeMove";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}

impl Handles<MakeMove> for Move {
    fn target(command: &MakeMove) -> String {
        command.id.clone()
    }
    fn decide((): &(), command: &MakeMove, _: &Cx<'_>) -> Result<Vec<MoveEvent>, Never> {
        let MakeMove { from, to, amount, .. } = command.clone();
        Ok(vec![MoveEvent::Moved { from, to, amount }])
    }
    fn reply((): &(), _: &MakeMove) {}
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Balance {
    pub balance: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Flowed {
    pub direction: String,
    pub amount: i64,
}

/// What flows in and out of each counter: a move reaches the counter it is
/// from through the `out` route, and the one it is to through `in`.
#[derive(Debug)]
pub struct Flows;

impl View for Flows {
    const NAME: &'static str = "Flows";
    type State = Balance;
    type Event = Flowed;
    type Context = ();
    type Rejection = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Move>();
    }
}

impl Folds<Move> for Flows {
    fn keys(_: &Ref<Move>, MoveEvent::Moved { from, to, .. }: &MoveEvent, (): &()) -> Vec<To> {
        vec![To::route("out", from), To::route("in", to)]
    }
    fn fold(flows: Balance, fold: &Fold<'_, Move>) -> Balance {
        let MoveEvent::Moved { amount, .. } = fold.event;
        match fold.route {
            Some("out") => Balance { balance: flows.balance - amount },
            _ => Balance { balance: flows.balance + amount },
        }
    }
    fn emit(fold: &Fold<'_, Move>, _: &Balance, _: &Balance) -> Vec<Flowed> {
        let MoveEvent::Moved { amount, .. } = fold.event;
        let direction = fold.route.unwrap_or_default().to_string();
        vec![Flowed { direction, amount: *amount }]
    }
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Standing {
    pub rich: bool,
}

/// Consumes Flows' events with Flows' state after each.
#[derive(Debug)]
pub struct Rich;

impl View for Rich {
    const NAME: &'static str = "Rich";
    type State = Standing;
    type Event = Never;
    type Context = ();
    type Rejection = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Emitted<Flows>>();
    }
}

impl Folds<Emitted<Flows>> for Rich {
    fn fold(_: Standing, fold: &Fold<'_, Emitted<Flows>>) -> Standing {
        Standing { rich: fold.state.balance >= 100 }
    }
}

#[derive(Debug)]
pub struct CapWhenOverdrawn;

impl Policy for CapWhenOverdrawn {
    const NAME: &'static str = "CapWhenOverdrawn";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Emitted<Flows>>();
    }
}

impl Reacts<Emitted<Flows>> for CapWhenOverdrawn {
    async fn react(&self, cx: Effects, trigger: Trigger<Emitted<Flows>>) {
        if trigger.state.balance < 0 {
            let _ = cx.send(Cap { id: trigger.source.id().into() }).await;
        }
    }
}

/// The approval system's one operation (upstream's `Approval.check`).
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Check {
    pub total: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Approved {
    pub ok: bool,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct ApprovalUnavailable;

impl Operation for Check {
    const SYSTEM: &'static str = "Approval";
    const NAME: &'static str = "check";
    type Output = Approved;
    type Error = ApprovalUnavailable;
}

/// Caps a counter whose total reaches 15, if the approval says so: without
/// an answer, the counter stays uncapped.
#[derive(Debug)]
pub struct CapWhenLarge;

impl Policy for CapWhenLarge {
    const NAME: &'static str = "CapWhenLarge";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Counter>();
    }
}

impl Reacts<Counter> for CapWhenLarge {
    fn reacts_to(event: &CounterEvent) -> bool {
        matches!(event, CounterEvent::Incremented { total, .. } if *total >= 15)
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Counter>) {
        let CounterEvent::Incremented { total, .. } = trigger.event else {
            return;
        };
        if cx.call(Check { total }).await.is_ok_and(|approved| approved.ok) {
            let _ = cx.send(Cap { id: trigger.source.id().into() }).await;
        }
    }
}

/// An hour after a counter is capped, remind someone.
#[derive(Debug)]
pub struct RemindWhenCapped;

impl Policy for RemindWhenCapped {
    const NAME: &'static str = "RemindWhenCapped";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Counter>();
    }
}

impl Reacts<Counter> for RemindWhenCapped {
    fn reacts_to(event: &CounterEvent) -> bool {
        *event == CounterEvent::Capped
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Counter>) {
        let remind = Remind { id: trigger.source.id().into() };
        cx.schedule(remind, Due::after(Duration::from_hours(1))).await;
    }
}

fn model() -> Model {
    Model::builder("Counters")
        .aggregate(Counter)
        .aggregate(Move)
        .view(Totals)
        .view(History)
        .view(Flows)
        .view(Rich)
        .policy(|_| CapWhenLarge)
        .policy(|_| CapWhenOverdrawn)
        .policy(|_| RemindWhenCapped)
        .build()
        .expect("the counters are well defined")
}

/// The counters, with the approval stubbed: a story answers each check.
fn counters() -> InMemory {
    InMemory::new(model()).stub::<Check>()
}
