use super::{Transfer, TransferEvent, TransferState};
use crate::Cents;
use crate::CurrentActor;
use alchemy_domain_test::{Command, Cx, Handles, Int, Message, Str, Symbolic};

/// Transfers of at least this much wait for an agent's approval.
pub const APPROVAL_THRESHOLD: Int = Int::new(10_000);

/// Ask to move money between two accounts; `ExecuteTransfer` carries it
/// out for whoever asked, once approved if it is large. The client picks
/// the transfer id, so a retry is idempotent.
#[derive(Clone, Debug, PartialEq, Message, Command, Symbolic)]
#[command(context = CurrentActor, rejection = RequestRejection)]
pub struct RequestTransfer {
    /// The id the client picks for the transfer, so a retry is idempotent.
    pub transfer_id: Str,
    /// The account to take the money from, by id.
    pub from: Str,
    /// The account to pay it into, by id.
    pub to: Str,
    /// How much to move, in cents: from `APPROVAL_THRESHOLD` on, it waits for approval.
    pub amount: Cents,
}

/// Why a transfer was not requested.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum RequestRejection {
    /// The transfer id is taken: a retry, or a clash.
    AlreadyRequested,
    /// The source and the destination are one account.
    SameAccount,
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
        Ok(vec![TransferEvent::Requested {
            from: command.from.clone(),
            to: command.to.clone(),
            amount: command.amount,
            requested_by: cx.context().clone(),
            needs_approval: command.amount >= APPROVAL_THRESHOLD,
        }])
    }
    fn reply(_: &TransferState, _: &RequestTransfer) {}
}
