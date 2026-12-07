//! A decision's receipt through a host: Rewrite.test.ts's "rewrites and
//! decisions" test, on its `Transfers` model (decision-model.ts's accounts
//! and transfer, and a rewrite that hides who a transfer came from).

use alchemy_domain_test::host::{Host, SendOptions};
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum AccountEvent {
    Deposited { amount: i64 },
    TransferSent { to: String, amount: i64 },
    TransferReceived { from: String, amount: i64 },
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Balance {
    pub balance: i64,
}

pub struct Account;

impl Aggregate for Account {
    const NAME: &'static str = "Account";
    type State = Balance;
    type Event = AccountEvent;
    type Commands = Deposit;
    fn evolve(account: Balance, event: &AccountEvent, _: &Envelope<'_>) -> Balance {
        let balance = match event {
            AccountEvent::Deposited { amount } | AccountEvent::TransferReceived { amount, .. } => {
                account.balance + amount
            }
            AccountEvent::TransferSent { amount, .. } => account.balance - amount,
        };
        Balance { balance }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Deposit {
    pub account: String,
    pub amount: i64,
}

impl Command for Deposit {
    const NAME: &'static str = "Deposit";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Deposit> for Account {
    fn target(command: &Deposit) -> String {
        command.account.clone()
    }
    fn decide(_: &Balance, cmd: &Deposit, _: &Cx<'_>) -> Result<Vec<AccountEvent>, Never> {
        Ok(vec![AccountEvent::Deposited { amount: cmd.amount }])
    }
    fn reply(_: &Balance, _: &Deposit) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct InsufficientFunds {
    pub balance: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct TransferMoney {
    pub from: String,
    pub to: String,
    pub amount: i64,
}

impl Command for TransferMoney {
    const NAME: &'static str = "TransferMoney";
    type Rejection = InsufficientFunds;
    type Reply = ();
}

/// Takes from one account what it gives the other.
pub struct Transfer;

impl Decision for Transfer {
    const NAME: &'static str = "TransferMoney";
    type Command = TransferMoney;
    type Reads = (Slot<Account>, Slot<Account>);
    fn reads(cmd: &TransferMoney) -> (String, String) {
        (cmd.from.clone(), cmd.to.clone())
    }
    fn decide(
        (from, to): &mut Self::Reads,
        cmd: &TransferMoney,
        _: &Cx<'_>,
    ) -> Result<(), InsufficientFunds> {
        let balance = from.state().balance;
        if cmd.amount > balance {
            return Err(InsufficientFunds { balance });
        }
        from.record(AccountEvent::TransferSent {
            to: cmd.to.clone(),
            amount: cmd.amount,
        });
        to.record(AccountEvent::TransferReceived {
            from: cmd.from.clone(),
            amount: cmd.amount,
        });
        Ok(())
    }
    fn reply(_: &Self::Reads, _: &TransferMoney) {}
}

/// Removes who a transfer came from.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct HideSender;

impl Rewrite for HideSender {
    const NAME: &'static str = "HideSender";
    type Aggregate = Account;
    const CHANGES: Variants<AccountEvent> = variants![AccountEvent::TransferReceived];
    fn event(&self, event: &AccountEvent, _: &Envelope<'_>) -> Option<AccountEvent> {
        Some(match event {
            AccountEvent::TransferReceived { amount, .. } => AccountEvent::TransferReceived {
                from: "hidden".into(),
                amount: *amount,
            },
            other => other.clone(),
        })
    }
}

fn transfers() -> Host {
    let model = Model::builder("Transfers")
        .aggregate::<Account>()
        .decision::<Transfer>()
        .rewrite::<HideSender>()
        .build()
        .unwrap();
    Host::builder(model).build().unwrap()
}

fn transfer(amount: i64) -> TransferMoney {
    TransferMoney {
        from: "a".into(),
        to: "b".into(),
        amount,
    }
}

#[test]
fn a_decision_sent_again_after_a_rewrite_answers_with_its_events_as_they_are_now() {
    let host = transfers();
    host.send(Deposit {
        account: "a".into(),
        amount: 100,
    })
    .unwrap();
    let first = host
        .send_with(transfer(30), SendOptions::id("t-1"))
        .unwrap();
    let sent = AccountEvent::TransferSent {
        to: "b".into(),
        amount: 30,
    };
    let received = |from: &str| AccountEvent::TransferReceived {
        from: from.into(),
        amount: 30,
    };
    assert_eq!(
        first.events_of::<Account>(),
        vec![sent.clone(), received("a")]
    );

    host.rewrite(&Account::at("b"), HideSender).unwrap();

    let again = host
        .send_with(transfer(30), SendOptions::id("t-1"))
        .unwrap();
    assert_eq!(again.commits, first.commits);
    assert_eq!(again.events_of::<Account>(), vec![sent, received("hidden")]);
    assert_eq!(host.state(&Account::at("a")), Balance { balance: 70 });
}

// Upstream keeps no fingerprint of a decision's command: another command
// under a decision's id answers the first receipt, as a resend does.
#[test]
fn a_decision_is_not_kept_when_rejected_and_answers_its_first_receipt_under_its_id() {
    let host = transfers();
    let refused = host.send_with(transfer(30), SendOptions::id("t-1"));
    assert_eq!(
        refused.unwrap_err().to_string(),
        "rejected with InsufficientFunds { balance: 0 }"
    );
    host.send(Deposit {
        account: "a".into(),
        amount: 100,
    })
    .unwrap();
    // Decided again, now that it fits.
    let first = host
        .send_with(transfer(30), SendOptions::id("t-1"))
        .unwrap();
    let other = host
        .send_with(transfer(40), SendOptions::id("t-1"))
        .unwrap();
    assert_eq!(other.commits, first.commits);
    assert_eq!(host.state(&Account::at("a")), Balance { balance: 70 });
}
