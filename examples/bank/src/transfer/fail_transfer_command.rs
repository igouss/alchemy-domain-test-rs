use super::{Transfer, TransferEvent, TransferState};
use alchemy_domain_test::{Command, Cx, Handles, Message};
use std::convert::Infallible;

/// The money could not move. It reports an outcome, so it never rejects.
#[derive(Clone, Debug, PartialEq, Message, Command)]
pub struct FailTransfer {
    /// The transfer whose money could not move.
    pub transfer_id: String,
    /// Why, as `TransferRefused::reason` words it.
    pub reason: String,
}

impl Handles<FailTransfer> for Transfer {
    fn target(command: &FailTransfer) -> String {
        command.transfer_id.clone()
    }
    fn decide(
        state: &TransferState,
        command: &FailTransfer,
        _: &Cx<'_>,
    ) -> Result<Vec<TransferEvent>, Infallible> {
        Ok(match state {
            TransferState::Pending(_) => {
                vec![TransferEvent::Failed { reason: command.reason.clone() }]
            }
            _ => vec![],
        })
    }
}
