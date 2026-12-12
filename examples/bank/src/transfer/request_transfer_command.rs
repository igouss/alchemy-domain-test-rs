use super::{Transfer, TransferEvent, TransferState};
use crate::Cents;
use crate::CurrentActor;
use alchemy_domain_test::prelude::*;

/// Transfers of at least this much wait for an agent's approval.
pub const APPROVAL_THRESHOLD: Int = Int::new(10_000);

/// Ask to move money between two accounts; `ExecuteTransfer` carries it
/// out for whoever asked, once approved if it is large. The client picks
/// the transfer id, so a retry is idempotent.
#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct RequestTransfer {
    pub transfer_id: Str,
    pub from: Str,
    pub to: Str,
    pub amount: Cents,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum RequestRejection {
    AlreadyRequested,
    SameAccount,
}

impl Command for RequestTransfer {
    const NAME: &'static str = "RequestTransfer";
    type Rejection = RequestRejection;
    type Reply = ();
    type Context = CurrentActor;
}

impl Handles<RequestTransfer> for Transfer {
    fn target(command: &RequestTransfer) -> String {
        command.transfer_id.to_string()
    }
    fn decide(
        state: &TransferState,
        command: &RequestTransfer,
        cx: &Cx<'_, CurrentActor>,
    ) -> Result<Vec<TransferEvent>, RequestRejection> {
        if !matches!(state, TransferState::New) {
            return Err(RequestRejection::AlreadyRequested);
        }
        if command.from == command.to {
            return Err(RequestRejection::SameAccount);
        }
        Ok(vec![TransferEvent::TransferRequested {
            from: command.from.clone(),
            to: command.to.clone(),
            amount: command.amount,
            requested_by: cx.context().clone(),
            needs_approval: command.amount >= APPROVAL_THRESHOLD,
        }])
    }
    fn reply(_: &TransferState, _: &RequestTransfer) {}
}
