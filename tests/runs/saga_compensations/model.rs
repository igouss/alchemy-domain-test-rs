//! The wallets a transfer moves money between, and the policy that starts
//! and interrupts a saga run per transfer.

use alchemy_domain_test::aggregate::Ref;
use alchemy_domain_test::saga::{Executes, Saga, Signal};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Handles, InMemory, Message, Model, Policy,
    Reacts, Trigger, story,
};
use std::convert::Infallible;
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(super) struct WalletState {
    pub open: bool,
    pub balance: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum WalletEvent {
    Opened { balance: i64 },
    Debited { transfer: String, amount: i64 },
    Credited { transfer: String, amount: i64 },
    Refunded { transfer: String, amount: i64 },
    Closed,
}

/// Wallets a transfer debits and credits.
#[derive(Debug, Block)]
pub(super) struct Wallet;
impl Aggregate for Wallet {
    type State = WalletState;
    type Event = WalletEvent;
    type Commands = (Debit, Credit, Refund);
    fn evolve(wallet: WalletState, event: &WalletEvent, _: &Envelope<'_>) -> WalletState {
        match event {
            WalletEvent::Opened { balance } => WalletState { open: true, balance: *balance },
            WalletEvent::Debited { amount, .. } => {
                WalletState { balance: wallet.balance - amount, ..wallet }
            }
            WalletEvent::Credited { amount, .. } | WalletEvent::Refunded { amount, .. } => {
                WalletState { balance: wallet.balance + amount, ..wallet }
            }
            WalletEvent::Closed => WalletState { open: false, ..wallet },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct Insufficient {
    pub balance: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct NotOpen;

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = Insufficient)]
pub(super) struct Debit {
    pub id: String,
    pub transfer: String,
    pub amount: i64,
}
impl Handles<Debit> for Wallet {
    fn target(command: &Debit) -> String {
        command.id.clone()
    }
    fn decide(
        wallet: &WalletState,
        debit: &Debit,
        _: &Cx<'_>,
    ) -> Result<Vec<WalletEvent>, Insufficient> {
        if wallet.balance < debit.amount {
            return Err(Insufficient { balance: wallet.balance });
        }
        Ok(vec![WalletEvent::Debited { transfer: debit.transfer.clone(), amount: debit.amount }])
    }
    fn reply(_: &WalletState, _: &Debit) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = NotOpen)]
pub(super) struct Credit {
    pub id: String,
    pub transfer: String,
    pub amount: i64,
}
impl Handles<Credit> for Wallet {
    fn target(command: &Credit) -> String {
        command.id.clone()
    }
    fn decide(
        wallet: &WalletState,
        credit: &Credit,
        _: &Cx<'_>,
    ) -> Result<Vec<WalletEvent>, NotOpen> {
        if !wallet.open {
            return Err(NotOpen);
        }
        Ok(vec![WalletEvent::Credited { transfer: credit.transfer.clone(), amount: credit.amount }])
    }
    fn reply(_: &WalletState, _: &Credit) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct Refund {
    pub id: String,
    pub transfer: String,
    pub amount: i64,
}
impl Handles<Refund> for Wallet {
    fn target(command: &Refund) -> String {
        command.id.clone()
    }
    fn decide(
        _: &WalletState,
        refund: &Refund,
        _: &Cx<'_>,
    ) -> Result<Vec<WalletEvent>, Infallible> {
        Ok(vec![WalletEvent::Refunded { transfer: refund.transfer.clone(), amount: refund.amount }])
    }
    fn reply(_: &WalletState, _: &Refund) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum TransferEvent {
    Requested { from: String, to: String, amount: i64, approval: bool },
    Cancelled,
}

/// A transfer is requested on its own aggregate, and a policy starts its saga.
#[derive(Debug, Block)]
pub(crate) struct Transfer;
impl Aggregate for Transfer {
    type State = ();
    type Event = TransferEvent;
    type Commands = (RequestTransfer, CancelTransfer);
    fn evolve((): (), _: &TransferEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct RequestTransfer {
    pub id: String,
    pub from: String,
    pub to: String,
    pub amount: i64,
    pub approval: bool,
}
impl Handles<RequestTransfer> for Transfer {
    fn target(command: &RequestTransfer) -> String {
        command.id.clone()
    }
    fn decide(
        (): &(),
        cmd: &RequestTransfer,
        _: &Cx<'_>,
    ) -> Result<Vec<TransferEvent>, Infallible> {
        Ok(vec![TransferEvent::Requested {
            from: cmd.from.clone(),
            to: cmd.to.clone(),
            amount: cmd.amount,
            approval: cmd.approval,
        }])
    }
    fn reply((): &(), _: &RequestTransfer) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct CancelTransfer {
    pub id: String,
}
impl Handles<CancelTransfer> for Transfer {
    fn target(command: &CancelTransfer) -> String {
        command.id.clone()
    }
    fn decide((): &(), _: &CancelTransfer, _: &Cx<'_>) -> Result<Vec<TransferEvent>, Infallible> {
        Ok(vec![TransferEvent::Cancelled])
    }
    fn reply((): &(), _: &CancelTransfer) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct Move {
    pub from: String,
    pub to: String,
    pub amount: i64,
    pub approval: bool,
}

/// Who approved a transfer that waited for approval.
#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct Moved {
    pub approved_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum MoveRefused {
    Insufficient { balance: i64 },
    DestinationClosed,
    NotApproved,
}

/// What a transfer that needs approval waits for: who approved it.
#[derive(Debug, Signal)]
#[signal(name = "approval", value = String)]
pub(super) struct Approval;

/// Waits for approval when the transfer needs it, for a day at most; then
/// debits and credits, and a credit the destination refuses undoes the debit.
#[derive(Clone, Copy, Debug, Saga)]
#[saga(input = Move, output = Moved, rejection = MoveRefused)]
pub(super) struct MoveMoney;

impl Executes<MoveMoney> for MoveMoney {
    async fn run(&self, cx: Effects, key: String, input: Move) -> Result<Moved, MoveRefused> {
        let Move { from, to, amount, approval } = input;
        let approved_by = if approval {
            let approver = cx.wait_for(Approval, Duration::from_hours(24)).await;
            Some(approver.ok_or(MoveRefused::NotApproved)?)
        } else {
            None
        };
        cx.send(Debit { id: from.clone(), transfer: key.clone(), amount })
            .await
            .map_err(|Insufficient { balance }| MoveRefused::Insufficient { balance })?;
        let transfer = key.clone();
        cx.compensate(move |cx| async move {
            let _ = cx.send(Refund { id: from, transfer, amount }).await;
        })
        .await;
        cx.send(Credit { id: to, transfer: key, amount })
            .await
            .map_err(|NotOpen| MoveRefused::DestinationClosed)?;
        Ok(Moved { approved_by })
    }
}

/// Starts a run of `S` for each transfer requested, and interrupts it when
/// the transfer is cancelled.
#[derive(Debug, Policy)]
#[policy(sources(Transfer))]
pub(super) struct Transfers<S: Saga<Input = Move> + Copy>(S);
impl<S: Saga<Input = Move> + Copy> Reacts<Transfer> for Transfers<S> {
    async fn react(&self, cx: Effects, trigger: Trigger<Transfer>) {
        let id = trigger.source.id();
        match trigger.event {
            TransferEvent::Requested { from, to, amount, approval } => {
                drop(cx.start(self.0, id, Move { from, to, amount, approval }).await);
            }
            TransferEvent::Cancelled => cx.saga(self.0, id).await.interrupt(),
        }
    }
}

pub(super) fn transfers<S: Saga<Input = Move> + Executes<S> + Copy>(saga: S) -> InMemory {
    InMemory::new(
        Model::builder("Bank")
            .aggregate(Wallet)
            .aggregate(Transfer)
            .policy(move |_| Transfers(saga))
            .saga(saga, move |_| saga)
            .build()
            .unwrap(),
    )
}

pub(super) fn alice() -> Ref<Wallet> {
    Wallet::at("alice")
}

pub(super) fn bob() -> Ref<Wallet> {
    Wallet::at("bob")
}

pub(super) fn t1() -> Ref<Transfer> {
    Transfer::at("t-1")
}

#[story]
pub(super) fn request(amount: i64) -> RequestTransfer {
    RequestTransfer { id: "t-1", from: "alice", to: "bob", amount, approval: false }
}

#[story]
pub(super) fn request_with_approval(amount: i64) -> RequestTransfer {
    RequestTransfer { id: "t-1", from: "alice", to: "bob", amount, approval: true }
}

#[story]
pub(super) fn requested(amount: i64) -> TransferEvent {
    TransferEvent::Requested { from: "alice", to: "bob", amount, approval: false }
}

#[story]
pub(super) fn requested_with_approval(amount: i64) -> TransferEvent {
    TransferEvent::Requested { from: "alice", to: "bob", amount, approval: true }
}

#[story]
pub(super) fn debited(amount: i64) -> WalletEvent {
    WalletEvent::Debited { transfer: "t-1", amount }
}

#[story]
pub(super) fn credited(amount: i64) -> WalletEvent {
    WalletEvent::Credited { transfer: "t-1", amount }
}

#[story]
pub(super) fn refunded(amount: i64) -> WalletEvent {
    WalletEvent::Refunded { transfer: "t-1", amount }
}
