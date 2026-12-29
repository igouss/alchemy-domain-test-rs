//! Rug #5: Compound fault injection combining redelivery, conflicting policy reordering,
//! exact `due == now` scheduled command ties, and mid-cascade auto-compaction.

use alchemy_domain_test::effects::Due;
use alchemy_domain_test::rewrite::{Compaction, Compacts};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Handles, InMemory, Invariant, Message, Model,
    Policy, Reacts, Trigger, Verify, act, rule,
};
use std::cell::Cell;
use std::convert::Infallible;
use std::rc::Rc;
use std::time::Duration;

#[derive(Debug, Block)]
struct Order;

#[derive(Clone, Debug, Default, PartialEq, Message)]
struct OrderState {
    placed: bool,
    flagged: i64,
    expired: bool,
    version_seen: u64,
}

#[derive(Clone, Debug, PartialEq, Message)]
enum OrderEvent {
    Placed,
    Flagged,
    Expired,
    Snap(OrderState),
}

impl Aggregate for Order {
    type State = OrderState;
    type Event = OrderEvent;
    type Commands = (Place, Flag, Expire, CheckReady);
    fn evolve(mut s: OrderState, e: &OrderEvent, env: &Envelope<'_>) -> OrderState {
        match e {
            OrderEvent::Placed => s.placed = true,
            OrderEvent::Flagged => s.flagged += 1,
            OrderEvent::Expired => s.expired = true,
            OrderEvent::Snap(snap) => s = snap.clone(),
        }
        s.version_seen = s.version_seen.max(env.seq);
        s
    }
    fn invariants() -> Vec<Invariant<OrderState>> {
        vec![Invariant::new("FlaggedAtMostOnce", rule!(|s| s.flagged <= 1))]
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Place;
impl Handles<Place> for Order {
    fn target(_: &Place) -> String {
        "o1".into()
    }
    fn decide(s: &OrderState, _: &Place, _: &Cx<'_>) -> Result<Vec<OrderEvent>, Infallible> {
        Ok(if s.placed { vec![] } else { vec![OrderEvent::Placed] })
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Flag {
    idempotent: bool,
}
impl Handles<Flag> for Order {
    fn target(_: &Flag) -> String {
        "o1".into()
    }
    fn decide(s: &OrderState, c: &Flag, _: &Cx<'_>) -> Result<Vec<OrderEvent>, Infallible> {
        if c.idempotent && s.flagged > 0 {
            return Ok(vec![]);
        }
        Ok(vec![OrderEvent::Flagged])
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Expire;
impl Handles<Expire> for Order {
    fn target(_: &Expire) -> String {
        "o1".into()
    }
    fn decide(s: &OrderState, _: &Expire, _: &Cx<'_>) -> Result<Vec<OrderEvent>, Infallible> {
        Ok(if s.expired { vec![] } else { vec![OrderEvent::Expired] })
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
struct NotReady;

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = NotReady)]
struct CheckReady;
impl Handles<CheckReady> for Order {
    fn target(_: &CheckReady) -> String {
        "o1".into()
    }
    fn decide(_: &OrderState, _: &CheckReady, _: &Cx<'_>) -> Result<Vec<OrderEvent>, NotReady> {
        Err(NotReady)
    }
}

#[derive(Debug, Block)]
struct OrderSnap;
impl Compaction for OrderSnap {
    type Aggregate = Order;
    fn rollup(s: &OrderState, _: &str, _: u64) -> Vec<OrderEvent> {
        vec![OrderEvent::Snap(s.clone())]
    }
}
impl Compacts<OrderSnap> for OrderSnap {
    fn after_events(&self) -> Option<u64> {
        Some(1)
    }
}

#[derive(Debug, Policy)]
#[policy(sources(Order))]
struct FlagPolicy {
    idempotent: bool,
    attempt: Rc<Cell<usize>>,
}
impl Reacts<Order> for FlagPolicy {
    fn reacts_to(event: &OrderEvent) -> bool {
        matches!(event, OrderEvent::Placed)
    }
    async fn react(&self, fx: Effects, _: Trigger<Order>) {
        if self.idempotent {
            let _ = fx.send(CheckReady).await;
            let _ = fx.send(Flag { idempotent: true }).await;
        } else {
            let n = self.attempt.get() + 1;
            self.attempt.set(n);
            let _ = fx.send_as(format!("chk-{n}"), CheckReady).await;
            let _ = fx.send_as(format!("flag-{n}"), Flag { idempotent: false }).await;
        }
        let _ = fx.schedule(Expire, Due::after(Duration::ZERO).id("due-now")).await;
    }
}

#[derive(Debug, Policy)]
#[policy(sources(Order))]
struct TimerPolicy;
impl Reacts<Order> for TimerPolicy {
    fn reacts_to(event: &OrderEvent) -> bool {
        matches!(event, OrderEvent::Placed)
    }
    async fn react(&self, fx: Effects, _: Trigger<Order>) {
        let _ = fx.schedule(Expire, Due::after(Duration::ZERO).id("due-now-2")).await;
    }
}

#[test]
fn compound_faults_catch_non_idempotent_policy_and_pass_idempotent_model() {
    let bad_attempt = Rc::new(Cell::new(0usize));
    let bad = Model::builder("CompoundBad")
        .aggregate(Order)
        .compaction(OrderSnap, |_| OrderSnap)
        .policy(move |_| FlagPolicy { idempotent: false, attempt: bad_attempt.clone() })
        .policy(|_| TimerPolicy)
        .build()
        .unwrap();
    let failed = Verify::new(&InMemory::new(bad))
        .commands([act(Place)])
        .depth(2)
        .walks(0, 0)
        .redeliver(true)
        .run();
    assert!(failed.is_err(), "compound faults must catch non-idempotent policy");

    let good_attempt = Rc::new(Cell::new(0usize));
    let good = Model::builder("CompoundGood")
        .aggregate(Order)
        .compaction(OrderSnap, |_| OrderSnap)
        .policy(move |_| FlagPolicy { idempotent: true, attempt: good_attempt.clone() })
        .policy(|_| TimerPolicy)
        .build()
        .unwrap();
    let passed = Verify::new(&InMemory::new(good))
        .commands([act(Place)])
        .depth(2)
        .walks(0, 0)
        .redeliver(true)
        .run();
    assert!(passed.is_ok(), "idempotent model must pass compound faults: {passed:?}");
}
