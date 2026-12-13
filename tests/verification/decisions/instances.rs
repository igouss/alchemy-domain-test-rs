//! The instances a decision reads: two slots of one instance are one, a receipt names each in
//! commit order, and a service made for the command sees them all.

use super::{CurrentActor, PaidOut, PayOut, deposited, in_memory};
use crate::transfers::{
    Account, AccountEvent, Balance, Deposit, InsufficientFunds, Transfer, TransferMoney,
};
use alchemy_domain_test::aggregate::Commit;
use alchemy_domain_test::decision::{Decision, DecisionReplies, Slot};
use alchemy_domain_test::{
    Aggregate, Command, Cx, Effects, InMemory, Message, Model, Policy, Reacts, Story, Trigger,
    story,
};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = InsufficientFunds)]
pub(super) struct Vouch {
    pub voucher: String,
    pub to: String,
    pub amount: i64,
}

/// Credits an account on what another holds: it reads both, and records only
/// on the one it credits.
pub(super) struct Voucher;

impl Decision for Voucher {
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
}

/// The commits of each receipt a policy got back, in the order it got them.
#[derive(Clone, Default)]
pub(super) struct Receipts(Rc<RefCell<Vec<Vec<String>>>>);

/// On every deposit, moves 10 of it to `a` and vouches 1 of it to `b`,
/// keeping what each receipt says it committed.
#[derive(Clone, Policy)]
#[policy(sources(Account))]
pub(super) struct Forward(Receipts);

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

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct Stale {
    pub version: u64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct Version {
    pub version: u64,
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = Stale, reply = Version)]
pub(super) struct DepositAt {
    pub account: String,
    pub version: u64,
    pub amount: i64,
}

/// Deposits only on the version the command expects, and replies the version after.
pub(super) struct Expecting;

impl Decision for Expecting {
    type Command = DepositAt;
    type Reads = Slot<Account>;
    fn reads(cmd: &DepositAt) -> String {
        cmd.account.clone()
    }
    fn decide(account: &mut Self::Reads, cmd: &DepositAt, _: &Cx<'_>) -> Result<(), Stale> {
        let version = account.version();
        if version != cmd.version {
            return Err(Stale { version });
        }
        account.record(deposited(cmd.amount));
        Ok(())
    }
}

impl DecisionReplies for Expecting {
    fn reply(account: &Self::Reads, _: &DepositAt) -> Version {
        Version { version: account.version() }
    }
}

#[test]
#[story]
fn a_slot_is_read_at_its_version_and_replies_at_the_version_after() {
    let model = Model::builder("Versions").aggregate(Account).decision(Expecting).build().unwrap();
    let a = Account::at("a");
    Story::new()
        .given(&a, [deposited(1), deposited(2)])
        .when(DepositAt { account: "a", version: 1, amount: 3 })
        .rejected(Stale { version: 2 })
        .then_nothing(&a)
        .when(DepositAt { account: "a", version: 2, amount: 3 })
        .replied(Version { version: 3 })
        .then(&a, [deposited(3)])
        .check_on(&InMemory::new(model));
}

/// The reply and the accounts' events of each receipt a policy got back.
#[derive(Clone, Default)]
pub(super) struct Answers(Rc<RefCell<Vec<Receipt>>>);

/// A receipt's reply and the accounts' events it committed.
type Receipt = (Balance, Vec<AccountEvent>);

/// On every deposit, moves 10 of it to `a`, keeping what the receipt answered.
#[derive(Clone, Policy)]
#[policy(sources(Account))]
pub(super) struct Move(Answers);

impl Reacts<Account> for Move {
    fn reacts_to(event: &AccountEvent) -> bool {
        matches!(event, AccountEvent::Deposited { .. })
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Account>) {
        let from = trigger.source.id().to_string();
        let moved = cx.send(TransferMoney { from, to: "a".into(), amount: 10 }).await;
        let answers = moved.ok().map(|receipt| (receipt.reply.clone(), receipt.events_of(Account)));
        self.0.0.borrow_mut().extend(answers);
    }
}

#[test]
#[story]
fn a_receipt_carries_the_reply_and_the_events_the_command_committed() {
    let answers = Answers::default();
    let kept = answers.clone();
    let model = Model::builder("Moving")
        .aggregate(Account)
        .decision(Transfer)
        .policy(move |_| Move(kept.clone()))
        .build()
        .unwrap();
    Story::new()
        .when(Deposit { account: "z", amount: 50 })
        .then(
            &Account::at("z"),
            [deposited(50), AccountEvent::TransferSent { to: "a", amount: 10 }],
        )
        .then(&Account::at("a"), [AccountEvent::TransferReceived { from: "z", amount: 10 }])
        .check_on(&InMemory::new(model));
    assert_eq!(
        *answers.0.borrow(),
        [(
            Balance { balance: 40 },
            vec![
                AccountEvent::TransferSent { to: "a", amount: 10 },
                AccountEvent::TransferReceived { from: "z", amount: 10 },
            ],
        )]
    );
}
