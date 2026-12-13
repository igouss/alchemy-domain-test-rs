//! A decision's receipt through a host (Rewrite.test.ts's "rewrites and decisions"): sent again
//! after a rewrite it answers its events as they are now; a rejected one is not kept.

use crate::transfers::{Account, AccountEvent, Balance, Deposit, Transfer, transfer};
use alchemy_domain_test::host::{Host, SendOptions};
use alchemy_domain_test::message::Variants;
use alchemy_domain_test::rewrite::Rewrite;
use alchemy_domain_test::{Aggregate, Block, Envelope, Message, Model, story, variants};

/// Removes who a transfer came from.
#[derive(Clone, Debug, PartialEq, Message, Block)]
pub(super) struct HideSender;

impl Rewrite for HideSender {
    type Aggregate = Account;
    const CHANGES: Variants<AccountEvent> = variants![AccountEvent::TransferReceived];
    fn event(&self, event: &AccountEvent, _: &Envelope<'_>) -> Option<AccountEvent> {
        Some(match event {
            AccountEvent::TransferReceived { amount, .. } => {
                AccountEvent::TransferReceived { from: "hidden".into(), amount: *amount }
            }
            other => other.clone(),
        })
    }
}

fn transfers() -> Host {
    let model = Model::builder("Transfers")
        .aggregate(Account)
        .decision(Transfer)
        .rewrite::<HideSender>()
        .build()
        .unwrap();
    Host::builder(model).build().unwrap()
}

/// Upstream: Rewrite.test.ts "a decision sent again after a rewrite answers with its events as they are now"
#[test]
#[story]
fn a_decision_sent_again_after_a_rewrite_answers_with_its_events_as_they_are_now() {
    let host = transfers();
    host.send(Deposit { account: "a", amount: 100 }).unwrap();
    let first = host.send_with(transfer(30), SendOptions::id("t-1")).unwrap();
    let sent = AccountEvent::TransferSent { to: "b", amount: 30 };
    assert_eq!(
        first.events_of(Account),
        vec![sent.clone(), AccountEvent::TransferReceived { from: "a", amount: 30 }]
    );

    host.rewrite(&Account::at("b"), HideSender).unwrap();

    let again = host.send_with(transfer(30), SendOptions::id("t-1")).unwrap();
    assert_eq!(again.commits, first.commits);
    assert_eq!(
        again.events_of(Account),
        vec![sent, AccountEvent::TransferReceived { from: "hidden", amount: 30 }]
    );
    assert_eq!(host.state(&Account::at("a")).unwrap(), Balance { balance: 70 });
}

// Upstream keeps no fingerprint of a decision's command: another command
// under a decision's id answers the first receipt, as a resend does.
#[test]
#[story]
fn a_decision_is_not_kept_when_rejected_and_answers_its_first_receipt_under_its_id() {
    let host = transfers();
    let refused = host.send_with(transfer(30), SendOptions::id("t-1"));
    assert_eq!(refused.unwrap_err().to_string(), "rejected with InsufficientFunds { balance: 0 }");
    host.send(Deposit { account: "a", amount: 100 }).unwrap();
    // Decided again, now that it fits.
    let first = host.send_with(transfer(30), SendOptions::id("t-1")).unwrap();
    let other = host.send_with(transfer(40), SendOptions::id("t-1")).unwrap();
    assert_eq!(other.commits, first.commits);
    assert_eq!(host.state(&Account::at("a")).unwrap(), Balance { balance: 70 });
}
