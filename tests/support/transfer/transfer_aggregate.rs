use alchemy_domain_test::*;

#[derive(Clone, Debug, PartialEq)]
pub enum TransferEvent {
    TransferRequested {
        from: String,
        to: String,
        amount: i64,
    },
    TransferCompleted,
    TransferFailed {
        reason: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum TransferState {
    #[default]
    New,
    Pending,
    Completed,
    Failed,
}

pub struct Transfer;

impl Aggregate for Transfer {
    const NAME: &'static str = "Transfer";
    type State = TransferState;
    type Event = TransferEvent;
    fn evolve(_: TransferState, event: &TransferEvent) -> TransferState {
        match event {
            TransferEvent::TransferRequested { .. } => TransferState::Pending,
            TransferEvent::TransferCompleted => TransferState::Completed,
            TransferEvent::TransferFailed { .. } => TransferState::Failed,
        }
    }
}
