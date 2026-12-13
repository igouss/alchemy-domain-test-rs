use super::{Transfer, TransferEvent, TransferState};
use alchemy_domain_test::{Command, Cx, Handles, Message, Str, Symbolic};
use std::convert::Infallible;

/// The money could not move. It reports an outcome, so it never rejects.
#[derive(Clone, Debug, PartialEq, Message, Command, Symbolic)]
pub struct FailTransfer {
    /// The transfer whose money could not move.
    pub transfer_id: Str,
    /// Why, as `TransferRefused::reason` words it.
    pub reason: Str,
}

impl Handles<FailTransfer> for Transfer {
    fn target(command: &FailTransfer) -> String {
        command.transfer_id.to_string()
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
    fn reply(_: &TransferState, _: &FailTransfer) {}
}
