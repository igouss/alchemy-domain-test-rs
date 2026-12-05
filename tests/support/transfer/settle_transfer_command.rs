use super::{Transfer, TransferEvent, TransferState};
use alchemy_domain_test::*;

#[derive(Clone, Debug, PartialEq)]
pub struct SettleTransfer {
    pub transfer_id: String,
    /// Why it failed; `None` when it completed.
    pub failure: Option<String>,
}

impl Command for SettleTransfer {
    type Aggregate = Transfer;
    type Rejection = Never;
    type Reply = ();
    fn target(&self) -> String {
        self.transfer_id.clone()
    }
}

impl Handles<SettleTransfer> for Transfer {
    fn decide(
        state: &TransferState,
        command: &SettleTransfer,
        _: &Cx<'_>,
    ) -> Result<Vec<TransferEvent>, Never> {
        Ok(match (state, &command.failure) {
            (TransferState::Pending, None) => vec![TransferEvent::TransferCompleted],
            (TransferState::Pending, Some(reason)) => vec![TransferEvent::TransferFailed {
                reason: reason.clone(),
            }],
            _ => vec![],
        })
    }
    fn reply(_: &TransferState, _: &SettleTransfer) {}
}
