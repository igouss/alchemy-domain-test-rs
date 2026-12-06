use super::{Transfer, TransferEvent, TransferState};
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct RequestTransfer {
    pub transfer_id: Str,
    pub from: Str,
    pub to: Str,
    pub amount: Int,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct AlreadyRequested;

impl Command for RequestTransfer {
    const NAME: &'static str = "RequestTransfer";
    type Rejection = AlreadyRequested;
    type Reply = ();
}

impl Handles<RequestTransfer> for Transfer {
    fn target(command: &RequestTransfer) -> String {
        command.transfer_id.to_string()
    }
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
