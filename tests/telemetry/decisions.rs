//! A decision's command: sent and decided under the decision's name, on no
//! instance of its own. The bank has no decision, and one reading its
//! accounts would leave their rules unproved (`Gap::Decision`), so the
//! model is here.

use super::*;
use alchemy_domain_test::telemetry::{Counter, SpanKind};

#[test]
fn a_decision_is_sent_and_decided_under_its_name() {
    let (w1, w2) = (Wallet::at("w-1"), Wallet::at("w-2"));
    let recorder = Recorder::new();
    Story::new(wallets())
        .telemetry(recorder.clone())
        .scenario()
        .given(&w1, [WalletEvent::Filled { amount: 100 }])
        .when(pay(30))
        .then(&w1, [WalletEvent::Paid { amount: 30 }])
        .then(&w2, [WalletEvent::Received { amount: 30 }])
        .when(pay(500))
        .rejected(Short { balance: 70 })
        .check();

    let [send, refused_send] = recorder
        .named("Domain.send Pay")
        .try_into()
        .expect("two sends");
    let [decide, refused] = recorder
        .named("Domain.decide Pay")
        .try_into()
        .expect("two decides");
    assert_eq!((send.kind, parent(&send)), (SpanKind::Client, None));
    assert_eq!(
        send.attributes,
        vec![
            (DomainAttribute::Decision.into(), "Pay".into()),
            (DomainAttribute::CommandId.into(), "story:2".into()),
            (DomainAttribute::CorrelationId.into(), "story:2".into()),
            (DomainAttribute::Outcome.into(), "accepted".into()),
        ]
    );
    assert_eq!(
        (decide.kind, parent(&decide)),
        (SpanKind::Server, Some(&send.context))
    );
    // No instance of its own: no stream, no version, and no span event.
    assert_eq!(
        decide.attributes,
        vec![
            (DomainAttribute::Decision.into(), "Pay".into()),
            (DomainAttribute::Command.into(), "Pay".into()),
            (DomainAttribute::CommandId.into(), "story:2".into()),
            (DomainAttribute::CorrelationId.into(), "story:2".into()),
            (DomainAttribute::Outcome.into(), "accepted".into()),
            (DomainAttribute::Events.into(), 2_i64.into()),
        ]
    );
    assert_eq!(decide.events, Vec::new());
    for span in [&refused_send, &refused] {
        assert_eq!(
            span.attribute(DomainAttribute::Outcome),
            Some(&"Short".into())
        );
    }
    assert_eq!(parent(&refused), Some(&refused_send.context));

    // Counted under the decision's name.
    let commands = |outcome| {
        recorder.counter(
            Counter::Commands,
            &[
                (DomainAttribute::Aggregate, "Pay"),
                (DomainAttribute::Command, "Pay"),
                (DomainAttribute::Outcome, outcome),
            ],
        )
    };
    assert_eq!((commands("accepted"), commands("Short")), (1, 1));
    for event in ["Paid", "Received"] {
        let events = [
            (DomainAttribute::Aggregate, "Pay"),
            (DomainAttribute::Event, event),
        ];
        assert_eq!(recorder.counter(Counter::Events, &events), 1, "{event}");
    }
    all_ended_well(&recorder);
}

fn pay(amount: i64) -> Pay {
    Pay {
        from: "w-1".into(),
        to: "w-2".into(),
        amount,
    }
}

struct Wallet;
#[derive(Clone, Debug, PartialEq, Message)]
enum WalletEvent {
    Filled { amount: i64 },
    Paid { amount: i64 },
    Received { amount: i64 },
}
impl Aggregate for Wallet {
    const NAME: &'static str = "Wallet";
    type State = i64;
    type Event = WalletEvent;
    type Commands = ();
    fn evolve(balance: i64, event: &WalletEvent, _: &Envelope<'_>) -> i64 {
        match event {
            WalletEvent::Filled { amount } | WalletEvent::Received { amount } => balance + amount,
            WalletEvent::Paid { amount } => balance - amount,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
struct Pay {
    from: String,
    to: String,
    amount: i64,
}
#[derive(Clone, Debug, PartialEq, Message)]
struct Short {
    balance: i64,
}
impl Command for Pay {
    const NAME: &'static str = "Pay";
    type Rejection = Short;
    type Reply = ();
}

/// Takes from one wallet what it gives the other.
struct Payment;
impl Decision for Payment {
    const NAME: &'static str = "Pay";
    type Command = Pay;
    type Reads = (Slot<Wallet>, Slot<Wallet>);
    fn reads(pay: &Pay) -> (String, String) {
        (pay.from.clone(), pay.to.clone())
    }
    fn decide((from, to): &mut Self::Reads, pay: &Pay, _: &Cx<'_>) -> Result<(), Short> {
        let balance = *from.state();
        if pay.amount > balance {
            return Err(Short { balance });
        }
        from.record(WalletEvent::Paid { amount: pay.amount });
        to.record(WalletEvent::Received { amount: pay.amount });
        Ok(())
    }
    fn reply(_: &Self::Reads, _: &Pay) {}
}

fn wallets() -> Model {
    Model::builder("Wallets")
        .aggregate::<Wallet>()
        .decision::<Payment>()
        .build()
        .expect("the wallets are well defined")
}
