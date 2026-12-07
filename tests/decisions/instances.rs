//! The instances a decision reads: two slots of one instance are one, a
//! receipt names every instance read in the order they commit, and a
//! service made for the command sees them all.

use super::{
    Account, AccountEvent, Balance, CurrentActor, Deposit, InsufficientFunds, PaidOut, PayOut,
    Transfer, TransferMoney, deposited, in_memory,
};
use alchemy_domain_test::aggregate::Commit;
use alchemy_domain_test::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Vouch {
    pub voucher: String,
    pub to: String,
    pub amount: i64,
}

impl Command for Vouch {
    const NAME: &'static str = "Vouch";
    type Rejection = InsufficientFunds;
    type Reply = ();
}

/// Credits an account on what another holds: it reads both, and records only
/// on the one it credits.
pub struct Voucher;

impl Decision for Voucher {
    const NAME: &'static str = "Vouch";
    type Command = Vouch;
    type Reads = (Slot<Account>, Slot<Account>);
    fn reads(cmd: &Vouch) -> (String, String) {
        (cmd.voucher.clone(), cmd.to.clone())
    }
    fn decide(
        (voucher, to): &mut Self::Reads,
        cmd: &Vouch,
        _: &Cx<'_>,
    ) -> Result<(), InsufficientFunds> {
        let balance = voucher.state().balance;
        if cmd.amount > balance {
            return Err(InsufficientFunds { balance });
        }
        to.record(AccountEvent::TransferReceived {
            from: voucher.id().to_string(),
            amount: cmd.amount,
        });
        Ok(())
    }
    fn reply(_: &Self::Reads, _: &Vouch) {}
}

/// The commits of each receipt a policy got back, in the order it got them.
#[derive(Clone, Default)]
pub struct Receipts(Rc<RefCell<Vec<Vec<String>>>>);

/// On every deposit, moves 10 of it to `a` and vouches 1 of it to `b`,
/// keeping what each receipt says it committed.
#[derive(Clone)]
pub struct Forward(Receipts);

impl Policy for Forward {
    const NAME: &'static str = "Forward";
    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Account>();
    }
}

impl Reacts<Account> for Forward {
    fn reacts_to(event: &AccountEvent) -> bool {
        matches!(event, AccountEvent::Deposited { .. })
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Account>) {
        let from = trigger.source.id().to_string();
        let commits = |commits: Vec<Commit>| {
            commits.iter().map(|commit| format!("{}@{}", commit.stream, commit.version)).collect()
        };
        let moved = cx.send(TransferMoney { from: from.clone(), to: "a".into(), amount: 10 }).await;
        let vouched = cx.send(Vouch { voucher: from, to: "b".into(), amount: 1 }).await;
        let mut receipts = self.0.0.borrow_mut();
        receipts.extend(moved.ok().map(|receipt| commits(receipt.commits)));
        receipts.extend(vouched.ok().map(|receipt| commits(receipt.commits)));
    }
}

#[test]
#[story]
fn two_slots_of_one_instance_are_one_instance() {
    // Both slots read the same account: what each records commits on it, in
    // the order recorded, and the reply sees both.
    let a = Account::at("a");
    Story::new()
        .given(&a, [deposited(100)])
        .when(TransferMoney { from: "a", to: "a", amount: 30 })
        .replied(Balance { balance: 100 })
        .then(
            &a,
            [
                AccountEvent::TransferSent { to: "a", amount: 30 },
                AccountEvent::TransferReceived { from: "a", amount: 30 },
            ],
        )
        .check_on(&in_memory());
}

#[test]
#[story]
fn a_receipt_names_every_instance_read_in_the_order_they_commit() {
    // Upstream's Kernel commits a decision's instances in the order of their
    // streams' names, and its receipt names each one it read, events or not.
    let receipts = Receipts::default();
    let forwarded = receipts.clone();
    let model = Model::builder("Forwarding")
        .aggregate(Account)
        .decision(Transfer)
        .decision(Voucher)
        .policy(move |_| Forward(forwarded.clone()))
        .build()
        .unwrap();
    Story::new()
        .when(Deposit { account: "z", amount: 50 })
        .then(
            &Account::at("z"),
            [deposited(50), AccountEvent::TransferSent { to: "a", amount: 10 }],
        )
        .then(&Account::at("a"), [AccountEvent::TransferReceived { from: "z", amount: 10 }])
        .then(&Account::at("b"), [AccountEvent::TransferReceived { from: "z", amount: 1 }])
        .when(Deposit { account: "a", amount: 5 })
        .then(
            &Account::at("a"),
            [
                deposited(5),
                AccountEvent::TransferSent { to: "a", amount: 10 },
                AccountEvent::TransferReceived { from: "a", amount: 10 },
            ],
        )
        .then(&Account::at("b"), [AccountEvent::TransferReceived { from: "a", amount: 1 }])
        .check_on(&InMemory::new(model));
    assert_eq!(
        *receipts.0.borrow(),
        [
            // z → a reads z, then a: a commits first.
            vec!["Account/a@1", "Account/z@2"],
            // b is credited; z, which it read, records nothing.
            vec!["Account/b@1", "Account/z@2"],
            // a → a: one instance, one commit.
            vec!["Account/a@4"],
            vec!["Account/a@4", "Account/b@2"],
        ]
    );
}

#[test]
#[story]
fn a_service_made_for_a_decisions_command_sees_every_instance_it_names() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let log = seen.clone();
    Story::new()
        .given(&Account::at("a"), [deposited(100)])
        .provide_with(move |sent| {
            log.borrow_mut().push((
                sent.command.to_string(),
                sent.targets.iter().map(ToString::to_string).collect::<Vec<_>>(),
            ));
            Ok(CurrentActor { account: "a" })
        })
        .when(PayOut { from: "a", to: vec!["c", "b", "c"], amount: 1 })
        .replied(PaidOut { balance: 97, paid: vec![2, 1, 2] })
        .then(
            &Account::at("a"),
            [
                AccountEvent::TransferSent { to: "c", amount: 1 },
                AccountEvent::TransferSent { to: "b", amount: 1 },
                AccountEvent::TransferSent { to: "c", amount: 1 },
            ],
        )
        .then(&Account::at("b"), [AccountEvent::TransferReceived { from: "a", amount: 1 }])
        .then(
            &Account::at("c"),
            [
                AccountEvent::TransferReceived { from: "a", amount: 1 },
                AccountEvent::TransferReceived { from: "a", amount: 1 },
            ],
        )
        .when(Deposit { account: "b", amount: 1 })
        .then(&Account::at("b"), [deposited(1)])
        .check_on(&in_memory());
    // In the order the decision names them, as upstream's `instancesOf`.
    assert_eq!(
        *seen.borrow(),
        [
            ("PayOut".to_string(), strings(&["Account/a", "Account/c", "Account/b", "Account/c"])),
            ("Deposit".to_string(), strings(&["Account/b"])),
        ]
    );
}

fn strings(texts: &[&str]) -> Vec<String> {
    texts.iter().map(ToString::to_string).collect()
}
