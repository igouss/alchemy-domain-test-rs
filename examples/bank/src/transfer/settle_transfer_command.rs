use super::{Transfer, TransferEvent, TransferState};
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct SettleTransfer {
    pub transfer_id: Str,
    /// Why it failed; `None` when it completed.
    pub failure: Option<Str>,
}

impl Command for SettleTransfer {
    const NAME: &'static str = "SettleTransfer";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<SettleTransfer> for Transfer {
    fn target(command: &SettleTransfer) -> String {
        command.transfer_id.to_string()
    }
    fn decide(
        state: &TransferState,
        command: &SettleTransfer,
        _: &Cx<'_>,
    ) -> Result<Vec<TransferEvent>, Never> {
        Ok(match (state, &command.failure) {
            (TransferState::Pending, None) => vec![TransferEvent::TransferCompleted],
            (TransferState::Pending, Some(reason)) => {
                vec![TransferEvent::TransferFailed { reason: reason.clone() }]
            }
            _ => vec![],
        })
    }
    fn reply(_: &TransferState, _: &SettleTransfer) {}
}
