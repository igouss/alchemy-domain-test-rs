use super::{Transfer, TransferEvent, TransferState};
use crate::CurrentActor;
use alchemy_domain_test::prelude::*;

/// The bank approves a large transfer before its approval window closes.
#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct ApproveTransfer {
    pub transfer_id: Str,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum ApproveRejection {
    /// Only the bank approves a transfer: a customer may not.
    NotPermitted,
    /// The transfer is not waiting for approval: it never needed it, or it expired.
    NotAwaitingApproval,
}

impl Command for ApproveTransfer {
    const NAME: &'static str = "ApproveTransfer";
    type Rejection = ApproveRejection;
    type Reply = ();
}

impl Handles<ApproveTransfer> for Transfer {
    fn target(command: &ApproveTransfer) -> String {
        command.transfer_id.to_string()
    }
    fn decide(
        state: &TransferState,
        _: &ApproveTransfer,
        cx: &Cx<'_>,
    ) -> Result<Vec<TransferEvent>, ApproveRejection> {
        let approved_by = CurrentActor::of(cx);
        if matches!(approved_by, CurrentActor::Customer(_)) {
            return Err(ApproveRejection::NotPermitted);
        }
        let TransferState::AwaitingApproval(details) = state else {
            return Err(ApproveRejection::NotAwaitingApproval);
        };
        Ok(vec![TransferEvent::TransferApproved {
            from: details.from.clone(),
            to: details.to.clone(),
            amount: details.amount,
            requested_by: details.requested_by.clone(),
            approved_by,
        }])
    }
    fn reply(_: &TransferState, _: &ApproveTransfer) {}
}
