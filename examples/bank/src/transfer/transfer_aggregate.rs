use super::{RequestTransfer, SettleTransfer};
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum TransferEvent {
    TransferRequested { from: Str, to: Str, amount: Int },
    TransferCompleted,
    TransferFailed { reason: Str },
}

#[derive(Clone, Debug, Default, PartialEq, Message, Symbolic)]
pub enum TransferState {
    #[default]
    New,
    Pending,
    Completed,
    Failed,
}

#[derive(Debug)]
pub struct Transfer;

impl Aggregate for Transfer {
    const NAME: &'static str = "Transfer";
    type State = TransferState;
    type Event = TransferEvent;
    type Commands = (RequestTransfer, SettleTransfer);
    fn evolve(_: TransferState, event: &TransferEvent, _: &Envelope<'_>) -> TransferState {
        match event {
            TransferEvent::TransferRequested { .. } => TransferState::Pending,
            TransferEvent::TransferCompleted => TransferState::Completed,
            TransferEvent::TransferFailed { .. } => TransferState::Failed,
        }
    }
}
