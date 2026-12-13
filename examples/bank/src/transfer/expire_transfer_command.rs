use super::{Transfer, TransferEvent, TransferState};
use alchemy_domain_test::{Command, Cx, Handles, Message, Str, Symbolic};
use std::convert::Infallible;

/// The approval window closed. Scheduled by `TransferApprovalDeadline`: it
/// reports a fact, so it never rejects, and records nothing for a transfer
/// approved in time.
#[derive(Clone, Debug, PartialEq, Message, Command, Symbolic)]
pub struct ExpireTransfer {
    /// The transfer whose approval window closed.
    pub transfer_id: Str,
}

impl Handles<ExpireTransfer> for Transfer {
    fn target(command: &ExpireTransfer) -> String {
        command.transfer_id.to_string()
    }
    fn decide(
        state: &TransferState,
        _: &ExpireTransfer,
        _: &Cx<'_>,
    ) -> Result<Vec<TransferEvent>, Infallible> {
        Ok(match state {
            TransferState::AwaitingApproval(_) => {
                vec![TransferEvent::Failed { reason: "not approved in time".into() }]
            }
            _ => vec![],
        })
    }
    fn reply(_: &TransferState, _: &ExpireTransfer) {}
}
