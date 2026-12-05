use super::{Transfer, TransferEvent, TransferState};
use alchemy_domain_test::*;

#[derive(Clone, Debug, PartialEq)]
pub struct RequestTransfer {
    pub transfer_id: String,
    pub from: String,
    pub to: String,
    pub amount: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AlreadyRequested;

impl Command for RequestTransfer {
    type Aggregate = Transfer;
    type Rejection = AlreadyRequested;
    type Reply = ();
    fn target(&self) -> String {
        self.transfer_id.clone()
    }
}

impl Handles<RequestTransfer> for Transfer {
    fn decide(
        state: &TransferState,
        command: &RequestTransfer,
        _: &Cx<'_>,
    ) -> Result<Vec<TransferEvent>, AlreadyRequested> {
        match state {
            TransferState::New => Ok(vec![TransferEvent::TransferRequested {
                from: command.from.clone(),
                to: command.to.clone(),
                amount: command.amount,
            }]),
            _ => Err(AlreadyRequested),
        }
    }
    fn reply(_: &TransferState, _: &RequestTransfer) {}
}
