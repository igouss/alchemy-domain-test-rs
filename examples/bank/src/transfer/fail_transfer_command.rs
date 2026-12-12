use super::{Transfer, TransferEvent, TransferState};
use alchemy_domain_test::prelude::*;

/// The money could not move. It reports an outcome, so it never rejects.
#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct FailTransfer {
    pub transfer_id: Str,
    pub reason: Str,
}

impl Command for FailTransfer {
    const NAME: &'static str = "FailTransfer";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}

impl Handles<FailTransfer> for Transfer {
    fn target(command: &FailTransfer) -> String {
        command.transfer_id.to_string()
    }
    fn decide(
        state: &TransferState,
        command: &FailTransfer,
        _: &Cx<'_>,
    ) -> Result<Vec<TransferEvent>, Never> {
        Ok(match state {
            TransferState::Pending(_) => {
                vec![TransferEvent::TransferFailed { reason: command.reason.clone() }]
            }
            _ => vec![],
        })
    }
    fn reply(_: &TransferState, _: &FailTransfer) {}
}
