//! A policy over wallets and the payments between them runs per route, and
//! lists each of its sources once.

use alchemy_domain_test::block::Origin;
use alchemy_domain_test::model::{BlockRef, Consumer, DefinitionProblem, MissingSource};
use alchemy_domain_test::view::To;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Handles, InMemory, Message, Model, Policy,
    Reacts, Story, Trigger, story,
};
use std::convert::Infallible;

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum WalletEvent {
    Deposited { amount: i64 },
}

#[derive(Block)]
pub(super) struct Wallet;

impl Aggregate for Wallet {
    type State = ();
    type Event = WalletEvent;
    type Commands = Deposit;
    fn evolve((): (), _: &WalletEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct Deposit {
    pub wallet: String,
    pub amount: i64,
}

impl Handles<Deposit> for Wallet {
    fn target(command: &Deposit) -> String {
        command.wallet.clone()
    }
    fn decide((): &(), cmd: &Deposit, _: &Cx<'_>) -> Result<Vec<WalletEvent>, Infallible> {
        Ok(vec![WalletEvent::Deposited { amount: cmd.amount }])
    }
    fn reply((): &(), _: &Deposit) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum PaymentEvent {
    Sent { from: String, to: String, amount: i64 },
}

#[derive(Block)]
pub(super) struct Payment;

impl Aggregate for Payment {
    type State = ();
    type Event = PaymentEvent;
    type Commands = Send;
    fn evolve((): (), _: &PaymentEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct Send {
    pub id: String,
    pub from: String,
    pub to: String,
    pub amount: i64,
}

impl Handles<Send> for Payment {
    fn target(command: &Send) -> String {
        command.id.clone()
    }
    fn decide((): &(), cmd: &Send, _: &Cx<'_>) -> Result<Vec<PaymentEvent>, Infallible> {
        Ok(vec![PaymentEvent::Sent {
            from: cmd.from.clone(),
            to: cmd.to.clone(),
            amount: cmd.amount,
        }])
    }
    fn reply((): &(), _: &Send) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum ReviewEvent {
    Flagged { reason: String },
}

#[derive(Block)]
pub(super) struct Review;

impl Aggregate for Review {
    type State = ();
    type Event = ReviewEvent;
    type Commands = Flag;
    fn evolve((): (), _: &ReviewEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct Flag {
    pub wallet: String,
    pub reason: String,
}

impl Handles<Flag> for Review {
    fn target(command: &Flag) -> String {
        command.wallet.clone()
    }
    fn decide((): &(), cmd: &Flag, _: &Cx<'_>) -> Result<Vec<ReviewEvent>, Infallible> {
        Ok(vec![ReviewEvent::Flagged { reason: cmd.reason.clone() }])
    }
    fn reply((): &(), _: &Flag) {}
}

/// Keyed by wallet: a deposit and both sides of a payment each run in their
/// wallet's order (upstream's Projection.test.ts `LargeMovements`).
#[derive(Policy)]
#[policy(sources(Wallet, Payment))]
pub(super) struct LargeMovements;

impl LargeMovements {
    async fn flag(cx: &Effects, wallet: &str, amount: i64, reason: String) {
        if amount >= 100 {
            let _ = cx.send(Flag { wallet: wallet.to_string(), reason }).await;
        }
    }
}

impl Reacts<Wallet> for LargeMovements {
    async fn react(&self, cx: Effects, trigger: Trigger<Wallet>) {
        let WalletEvent::Deposited { amount } = trigger.event;
        Self::flag(&cx, &trigger.key, amount, "Deposited".into()).await;
    }
}

impl Reacts<Payment> for LargeMovements {
    fn keys(trigger: &Trigger<Payment>) -> Vec<To> {
        let PaymentEvent::Sent { from, to, .. } = &trigger.event;
        vec![To::route("out", from.clone()), To::route("in", to.clone())]
    }

    async fn react(&self, cx: Effects, trigger: Trigger<Payment>) {
        let PaymentEvent::Sent { amount, .. } = trigger.event;
        let reason = format!("Sent:{}", trigger.route.unwrap_or_default());
        Self::flag(&cx, &trigger.key, amount, reason).await;
    }
}

/// Upstream: Projection.test.ts "a keyed policy runs per route, over two sources"
#[test]
#[story]
fn a_keyed_policy_runs_per_route_over_two_sources() {
    let model = Model::builder("Wallets")
        .aggregate(Wallet)
        .aggregate(Payment)
        .aggregate(Review)
        .policy(|_| LargeMovements)
        .build()
        .unwrap();
    Story::new()
        .when(Deposit { wallet: "sam-1", amount: 150 })
        .then(&Wallet::at("sam-1"), [WalletEvent::Deposited { amount: 150 }])
        .then(&Review::at("sam-1"), [ReviewEvent::Flagged { reason: "Deposited" }])
        .when(Send { id: "p-1", from: "sam-1", to: "kim-1", amount: 120 })
        .then(&Payment::at("p-1"), [PaymentEvent::Sent { from: "sam-1", to: "kim-1", amount: 120 }])
        .then(&Review::at("sam-1"), [ReviewEvent::Flagged { reason: "Sent:out" }])
        .then(&Review::at("kim-1"), [ReviewEvent::Flagged { reason: "Sent:in" }])
        .check_on(&InMemory::new(model));
}

/// Lists one source twice, and one the model lacks.
#[derive(Policy)]
#[policy(sources(Wallet, Wallet, Payment))]
pub(super) struct Twice;

impl Reacts<Wallet> for Twice {
    async fn react(&self, _: Effects, _: Trigger<Wallet>) {}
}

impl Reacts<Payment> for Twice {
    async fn react(&self, _: Effects, _: Trigger<Payment>) {}
}

#[derive(Policy)]
pub(super) struct Deaf;

#[test]
#[story]
fn a_policy_lists_each_source_once_and_at_least_one() {
    let error = Model::builder("Wallets")
        .aggregate(Wallet)
        .policy(|_| Twice)
        .policy(|_| Deaf)
        .build()
        .err()
        .unwrap();
    assert_eq!(
        error.problems,
        vec![
            DefinitionProblem::SourceTwice {
                consumer: BlockRef { kind: Consumer::Policy, name: "Twice" },
                origin: Origin::Aggregate("Wallet"),
            },
            DefinitionProblem::NoSources {
                consumer: BlockRef { kind: Consumer::Policy, name: "Deaf" }
            },
            DefinitionProblem::MissingSource {
                consumer: BlockRef { kind: Consumer::Policy, name: "Twice" },
                missing: MissingSource::NoAggregate("Payment"),
            },
        ]
    );
}
