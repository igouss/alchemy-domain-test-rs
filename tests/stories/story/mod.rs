//! Upstream's story tests (Story.test.ts): the counter model they share is here, with its views
//! keyed two ways and the policies that cap and remind.

mod calls;
mod carriers;
mod clock;
mod collections_and_arity;
mod loops_and_quiet;
mod real_calls;
mod reports;
mod services;
mod several_errors;
mod steps;
mod waits;

use alchemy_domain_test::aggregate::Ref;
use alchemy_domain_test::effects::Due;
use alchemy_domain_test::saga::Operation;
use alchemy_domain_test::view::{Emitted, To};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Fold, Folds, Handles, InMemory, Message,
    Model, Policy, Reacts, Replies, RequestContext, Trigger, View,
};
use std::convert::Infallible;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum CounterEvent {
    Incremented { by: i64, total: i64 },
    Capped,
    WasReset { by: String },
    Reminded,
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(crate) struct CounterState {
    pub total: i64,
    pub capped: bool,
}

#[derive(Debug, Block)]
pub(crate) struct Counter;

impl Aggregate for Counter {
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
pub(crate) struct Total {
    pub total: i64,
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = TooBig, reply = Total)]
pub(crate) struct Increment {
    pub id: String,
    pub by: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct TooBig {
    pub max: i64,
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
}

impl Replies<Increment> for Counter {
    fn reply(counter: &CounterState, _: &Increment) -> Total {
        Total { total: counter.total }
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct Cap {
    pub id: String,
}

impl Handles<Cap> for Counter {
    fn target(command: &Cap) -> String {
        command.id.clone()
    }
    fn decide(
        counter: &CounterState,
        _: &Cap,
        _: &Cx<'_>,
    ) -> Result<Vec<CounterEvent>, Infallible> {
        Ok(if counter.capped { vec![] } else { vec![CounterEvent::Capped] })
    }
}

/// Who is operating a counter: provided as a session middleware would, read by `decide`.
#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct Operator(pub String);

impl RequestContext for Operator {}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct NotAnOperator;

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(context = Operator, rejection = NotAnOperator, reply = Total)]
pub(crate) struct ResetCounter {
    pub id: String,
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
}

impl Replies<ResetCounter> for Counter {
    fn reply(counter: &CounterState, _: &ResetCounter) -> Total {
        Total { total: counter.total }
    }
}

/// Never rejects, so it can be scheduled.
#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct Remind {
    pub id: String,
}

impl Handles<Remind> for Counter {
    fn target(command: &Remind) -> String {
        command.id.clone()
    }
    fn decide(
        counter: &CounterState,
        _: &Remind,
        _: &Cx<'_>,
    ) -> Result<Vec<CounterEvent>, Infallible> {
        Ok(if counter.capped { vec![CounterEvent::Reminded] } else { vec![] })
    }
}

#[derive(Debug, View)]
#[view(state = Total, sources(Counter))]
pub(crate) struct Totals;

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
pub(crate) struct Logged {
    pub by: i64,
}

/// A view without state that maps events.
#[derive(Debug, View)]
#[view(event = Logged, sources(Counter))]
pub(crate) struct History;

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
pub(crate) enum MoveEvent {
    Moved { from: String, to: String, amount: i64 },
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct MakeMove {
    pub id: String,
    pub from: String,
    pub to: String,
    pub amount: i64,
}

#[derive(Debug, Block)]
pub(crate) struct Move;

impl Aggregate for Move {
    type State = ();
    type Event = MoveEvent;
    type Commands = MakeMove;
    fn evolve((): (), _: &MoveEvent, _: &Envelope<'_>) {}
}

impl Handles<MakeMove> for Move {
    fn target(command: &MakeMove) -> String {
        command.id.clone()
    }
    fn decide((): &(), command: &MakeMove, _: &Cx<'_>) -> Result<Vec<MoveEvent>, Infallible> {
        let MakeMove { from, to, amount, .. } = command.clone();
        Ok(vec![MoveEvent::Moved { from, to, amount }])
    }
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(crate) struct Balance {
    pub balance: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct Flowed {
    pub direction: String,
    pub amount: i64,
}

/// What flows in and out of each counter: a move reaches the counter it is
/// from through the `out` route, and the one it is to through `in`.
#[derive(Debug, View)]
#[view(state = Balance, event = Flowed, sources(Move))]
pub(crate) struct Flows;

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
pub(crate) struct Standing {
    pub rich: bool,
}

/// Consumes Flows' events with Flows' state after each.
#[derive(Debug, View)]
#[view(state = Standing, sources(Emitted<Flows>))]
pub(crate) struct Rich;

impl Folds<Emitted<Flows>> for Rich {
    fn fold(_: Standing, fold: &Fold<'_, Emitted<Flows>>) -> Standing {
        Standing { rich: fold.state.balance >= 100 }
    }
}

#[derive(Debug, Policy)]
#[policy(sources(Emitted<Flows>))]
pub(crate) struct CapWhenOverdrawn;

impl Reacts<Emitted<Flows>> for CapWhenOverdrawn {
    async fn react(&self, cx: Effects, trigger: Trigger<Emitted<Flows>>) {
        if trigger.state.balance < 0 {
            let _ = cx.send(Cap { id: trigger.source.id().into() }).await;
        }
    }
}

/// The approval system's one operation (upstream's `Approval.check`).
#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct Check {
    pub total: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct Approved {
    pub ok: bool,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct ApprovalUnavailable;

impl Operation for Check {
    const SYSTEM: &'static str = "Approval";
    const NAME: &'static str = "check";
    type Output = Approved;
    type Error = ApprovalUnavailable;
}

/// Caps a counter whose total reaches 15, if the approval says so: without
/// an answer, the counter stays uncapped.
#[derive(Debug, Policy)]
#[policy(sources(Counter))]
pub(crate) struct CapWhenLarge;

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
#[derive(Debug, Policy)]
#[policy(sources(Counter))]
pub(crate) struct RemindWhenCapped;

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
