use super::{Transfer, TransferEvent, TransferState};
use alchemy_domain_test::prelude::*;

/// The approval window closed. Scheduled by `TransferApprovalDeadline`: it
/// reports a fact, so it never rejects, and records nothing for a transfer
/// approved in time.
#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct ExpireTransfer {
    pub transfer_id: Str,
}

impl Command for ExpireTransfer {
    const NAME: &'static str = "ExpireTransfer";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}

impl Handles<ExpireTransfer> for Transfer {
    fn target(command: &ExpireTransfer) -> String {
        command.transfer_id.to_string()
    }
    fn decide(
        state: &TransferState,
        _: &ExpireTransfer,
        _: &Cx<'_>,
    ) -> Result<Vec<TransferEvent>, Never> {
        Ok(match state {
            TransferState::AwaitingApproval(_) => {
                vec![TransferEvent::TransferFailed { reason: "not approved in time".into() }]
            }
            _ => vec![],
        })
    }
    fn reply(_: &TransferState, _: &ExpireTransfer) {}
}
