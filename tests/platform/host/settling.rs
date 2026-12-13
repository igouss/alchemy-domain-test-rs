//! How a settle stops short of idle: a model that keeps itself busy, and an adapter that settles
//! the host from inside a settle.

use alchemy_domain_test::host::{Host, HostError, block_on};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Handles, Message, Model, Policy, Reacts,
    Trigger, story,
};
use bank_domain::*;
use std::cell::{OnceCell, RefCell};
use std::convert::Infallible;
use std::rc::{Rc, Weak};

#[derive(Clone, Debug, PartialEq, Message)]
enum BallEvent {
    Bounced,
}

#[derive(Debug, Block)]
struct Ball;

impl Aggregate for Ball {
    type State = ();
    type Event = BallEvent;
    type Commands = Bounce;
    fn evolve((): (), _: &BallEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Bounce;

impl Handles<Bounce> for Ball {
    fn target(_: &Bounce) -> String {
        "b-1".to_string()
    }
    fn decide((): &(), _: &Bounce, _: &Cx<'_>) -> Result<Vec<BallEvent>, Infallible> {
        Ok(vec![BallEvent::Bounced])
    }
    fn reply((): &(), _: &Bounce) {}
}

/// Bounces the ball again each time it bounces.
#[derive(Debug, Policy)]
#[policy(sources(Ball))]
struct BounceBack;

impl Reacts<Ball> for BounceBack {
    fn reacts_to(_: &BallEvent) -> bool {
        true
    }
    async fn react(&self, cx: Effects, _: Trigger<Ball>) {
        let Ok(_) = cx.send(Bounce).await;
    }
}

#[test]
fn a_model_that_keeps_itself_busy_does_not_settle() {
    let model = Model::builder("Bouncing").aggregate(Ball).policy(|_| BounceBack).build().unwrap();
    let host = Host::builder(model).build().unwrap();
    host.send(Bounce).unwrap();
    let settled = block_on(host.settle());
    assert!(matches!(settled, Err(HostError::DidNotSettle)), "{settled:?}");
    assert_eq!(
        settled.unwrap_err().to_string(),
        "the domain did not settle (a policy or a saga is looping?)"
    );
}

#[test]
#[story]
fn an_adapter_that_settles_the_host_from_inside_a_settle_is_refused() {
    let built: Rc<OnceCell<Weak<Host>>> = Rc::default();
    let inner: Rc<RefCell<Option<Result<(), HostError>>>> = Rc::default();
    let (to_settle, settled_inside) = (built.clone(), inner.clone());
    let host = Host::builder(bank().unwrap())
        .provide(CurrentActor::Customer("sam".into()))
        .adapter::<Score, _, _>(move |_| {
            let (host, settled_inside) =
                (to_settle.get().and_then(Weak::upgrade), settled_inside.clone());
            async move {
                if let Some(host) = host {
                    *settled_inside.borrow_mut() = Some(host.settle().await);
                }
                Ok(Scored { risk: 0.05 })
            }
        })
        .build()
        .unwrap();
    let host = Rc::new(host);
    built.set(Rc::downgrade(&host)).unwrap();
    host.send(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }).unwrap();
    host.send(RecordSettlement { account_id: "a-1", settlement_id: "st-1", amount: 90_000 })
        .unwrap();
    // A withdrawal over the day's review threshold: the fraud review calls the check.
    host.send(WithdrawMoney { account_id: "a-1", amount: 60_000 }).unwrap();
    block_on(host.settle()).unwrap();
    let refused = inner.borrow_mut().take().expect("the fraud check was called");
    assert!(matches!(refused, Err(HostError::Reentered)), "{refused:?}");
    assert_eq!(
        refused.unwrap_err().to_string(),
        "the host was settled from inside its own settle (by an adapter's call?)"
    );
}

#[test]
#[story]
fn the_policies_that_are_ready_run_in_the_order_they_were_queued() {
    let scored: Rc<RefCell<Vec<String>>> = Rc::default();
    let asked = scored.clone();
    let host = Host::builder(bank().unwrap())
        .provide(CurrentActor::Customer("sam".into()))
        .adapter::<Score, _, _>(move |score| {
            asked.borrow_mut().push(score.account_id.to_string());
            async { Ok(Scored { risk: 0.05 }) }
        })
        .build()
        .unwrap();
    for id in ["a-2", "a-1"] {
        host.send(OpenAccount { account_id: id.into(), owner: "sam", tax_id: "tax-sam" }).unwrap();
        host.send(RecordSettlement {
            account_id: id.into(),
            settlement_id: "st-1",
            amount: 90_000,
        })
        .unwrap();
    }
    // Withdrawals over the day's review threshold: each queues a fraud review that calls the check.
    host.send(WithdrawMoney { account_id: "a-2", amount: 60_000 }).unwrap();
    host.send(WithdrawMoney { account_id: "a-1", amount: 60_000 }).unwrap();
    assert!(scored.borrow().is_empty());
    block_on(host.settle()).unwrap();
    assert_eq!(*scored.borrow(), ["a-2", "a-1"]);
}
