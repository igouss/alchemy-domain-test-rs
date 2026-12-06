//! A policy over wallets and the payments between them runs per route, and
//! lists each of its sources once.

use alchemy_domain_test::dynamic::Origin;
use alchemy_domain_test::model::{Consumer, DefinitionProblem, MissingSource};
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum WalletEvent {
    Deposited { amount: i64 },
}

pub struct Wallet;

impl Aggregate for Wallet {
    const NAME: &'static str = "Wallet";
    type State = ();
    type Event = WalletEvent;
    type Commands = Deposit;
    fn evolve((): (), _: &WalletEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Deposit {
    pub wallet: String,
    pub amount: i64,
}

impl Command for Deposit {
    const NAME: &'static str = "Deposit";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Deposit> for Wallet {
    fn target(command: &Deposit) -> String {
        command.wallet.clone()
    }
    fn decide((): &(), cmd: &Deposit, _: &Cx<'_>) -> Result<Vec<WalletEvent>, Never> {
        Ok(vec![WalletEvent::Deposited { amount: cmd.amount }])
    }
    fn reply((): &(), _: &Deposit) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum PaymentEvent {
    Sent {
        from: String,
        to: String,
        amount: i64,
    },
}

pub struct Payment;

impl Aggregate for Payment {
    const NAME: &'static str = "Payment";
    type State = ();
    type Event = PaymentEvent;
    type Commands = Send;
    fn evolve((): (), _: &PaymentEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Send {
    pub id: String,
    pub from: String,
    pub to: String,
    pub amount: i64,
}

impl Command for Send {
    const NAME: &'static str = "Send";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Send> for Payment {
    fn target(command: &Send) -> String {
        command.id.clone()
    }
    fn decide((): &(), cmd: &Send, _: &Cx<'_>) -> Result<Vec<PaymentEvent>, Never> {
        Ok(vec![PaymentEvent::Sent {
            from: cmd.from.clone(),
            to: cmd.to.clone(),
            amount: cmd.amount,
        }])
    }
    fn reply((): &(), _: &Send) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum ReviewEvent {
    Flagged { reason: String },
}

pub struct Review;

impl Aggregate for Review {
    const NAME: &'static str = "Review";
    type State = ();
    type Event = ReviewEvent;
    type Commands = Flag;
    fn evolve((): (), _: &ReviewEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Flag {
    pub wallet: String,
    pub reason: String,
}

impl Command for Flag {
    const NAME: &'static str = "Flag";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Flag> for Review {
    fn target(command: &Flag) -> String {
        command.wallet.clone()
    }
    fn decide((): &(), cmd: &Flag, _: &Cx<'_>) -> Result<Vec<ReviewEvent>, Never> {
        Ok(vec![ReviewEvent::Flagged {
            reason: cmd.reason.clone(),
        }])
    }
    fn reply((): &(), _: &Flag) {}
}

/// Keyed by wallet: a deposit and both sides of a payment each run in their
/// wallet's order (upstream's Projection.test.ts `LargeMovements`).
#[derive(Default)]
pub struct LargeMovements;

impl Policy for LargeMovements {
    const NAME: &'static str = "LargeMovements";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Wallet>().from::<Payment>();
    }
}

impl LargeMovements {
    async fn flag(cx: &Effects, wallet: &str, amount: i64, reason: String) {
        if amount >= 100 {
            let _ = cx
                .send(Flag {
                    wallet: wallet.to_string(),
                    reason,
                })
                .await;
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

fn flagged(reason: &str) -> ReviewEvent {
    ReviewEvent::Flagged {
        reason: reason.into(),
    }
}

#[test]
fn a_keyed_policy_runs_per_route_over_two_sources() {
    let model = Model::builder("Wallets")
        .aggregate::<Wallet>()
        .aggregate::<Payment>()
        .aggregate::<Review>()
        .policy::<LargeMovements>()
        .build()
        .unwrap();
    Story::new(model)
        .scenario()
        .when(Deposit {
            wallet: "sam-1".into(),
            amount: 150,
        })
        .then(
            &Wallet::at("sam-1"),
            [WalletEvent::Deposited { amount: 150 }],
        )
        .then(&Review::at("sam-1"), [flagged("Deposited")])
        .when(Send {
            id: "p-1".into(),
            from: "sam-1".into(),
            to: "kim-1".into(),
            amount: 120,
        })
        .then(
            &Payment::at("p-1"),
            [PaymentEvent::Sent {
                from: "sam-1".into(),
                to: "kim-1".into(),
                amount: 120,
            }],
        )
        .then(&Review::at("sam-1"), [flagged("Sent:out")])
        .then(&Review::at("kim-1"), [flagged("Sent:in")])
        .check();
}

/// Lists one source twice, and one the model lacks.
#[derive(Default)]
pub struct Twice;

impl Policy for Twice {
    const NAME: &'static str = "Twice";
    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Wallet>().from::<Wallet>().from::<Payment>();
    }
}

impl Reacts<Wallet> for Twice {
    async fn react(&self, _: Effects, _: Trigger<Wallet>) {}
}

impl Reacts<Payment> for Twice {
    async fn react(&self, _: Effects, _: Trigger<Payment>) {}
}

#[derive(Default)]
pub struct Deaf;

impl Policy for Deaf {
    const NAME: &'static str = "Deaf";
    fn sources(_: &mut PolicySources<Self>) {}
}

#[test]
fn a_policy_lists_each_source_once_and_at_least_one() {
    let error = Model::builder("Wallets")
        .aggregate::<Wallet>()
        .policy::<Twice>()
        .policy::<Deaf>()
        .build()
        .err()
        .unwrap();
    assert_eq!(
        error.problems,
        vec![
            DefinitionProblem::SourceTwice {
                consumer: Consumer::Policy("Twice".into()),
                origin: Origin::Aggregate("Wallet".into()),
            },
            DefinitionProblem::NoSources {
                consumer: Consumer::Policy("Deaf".into()),
            },
            DefinitionProblem::MissingSource {
                consumer: Consumer::Policy("Twice".into()),
                missing: MissingSource::NoAggregate("Payment".into()),
            },
        ]
    );
}
