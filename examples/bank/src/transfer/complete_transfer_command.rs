use super::{Transfer, TransferEvent, TransferState};
use alchemy_domain_test::prelude::*;

/// The money arrived. It reports an outcome, so it never rejects.
#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct CompleteTransfer {
    pub transfer_id: Str,
}

impl Command for CompleteTransfer {
    const NAME: &'static str = "CompleteTransfer";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}

impl Handles<CompleteTransfer> for Transfer {
    fn target(command: &CompleteTransfer) -> String {
        command.transfer_id.to_string()
    }
    fn decide(
        state: &TransferState,
        _: &CompleteTransfer,
        _: &Cx<'_>,
    ) -> Result<Vec<TransferEvent>, Never> {
        Ok(match state {
            TransferState::Pending(_) => vec![TransferEvent::TransferCompleted],
            _ => vec![],
        })
    }
    fn reply(_: &TransferState, _: &CompleteTransfer) {}
}
