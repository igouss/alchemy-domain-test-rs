use super::{Transfer, TransferEvent, TransferState};
use alchemy_domain_test::prelude::*;
use std::convert::Infallible;

/// The money arrived. It reports an outcome, so it never rejects.
#[derive(Clone, Debug, PartialEq, Message, Command, Symbolic)]
pub struct CompleteTransfer {
    /// The transfer whose money arrived.
    pub transfer_id: Str,
}

impl Handles<CompleteTransfer> for Transfer {
    fn target(command: &CompleteTransfer) -> String {
        command.transfer_id.to_string()
    }
    fn decide(
        state: &TransferState,
        _: &CompleteTransfer,
        _: &Cx<'_>,
    ) -> Result<Vec<TransferEvent>, Infallible> {
        Ok(match state {
            TransferState::Pending(_) => vec![TransferEvent::Completed],
            _ => vec![],
        })
    }
    fn reply(_: &TransferState, _: &CompleteTransfer) {}
}
