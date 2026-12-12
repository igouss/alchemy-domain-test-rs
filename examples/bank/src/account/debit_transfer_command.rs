use super::{Account, AccountEvent, AccountState, Refusal};
use crate::Cents;
use crate::CurrentActor;
use alchemy_domain_test::prelude::*;

/// Take a transfer's amount out of the source account, if the transfer's
/// requester may. Sent by `ExecuteTransfer`: who requested the transfer is
/// a fact recorded on it, so it is input rather than who sends.
#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct DebitTransfer {
    pub account_id: Str,
    pub transfer_id: Str,
    pub amount: Cents,
    pub requested_by: CurrentActor,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum DebitRejection {
    NotOpen,
    NotOwner,
    Frozen { reason: Str },
    InsufficientFunds { balance: Int, requested: Cents },
}

impl From<Refusal> for DebitRejection {
    fn from(refusal: Refusal) -> DebitRejection {
        match refusal {
            Refusal::NotOpen => DebitRejection::NotOpen,
            Refusal::NotOwner => DebitRejection::NotOwner,
        }
    }
}

impl Command for DebitTransfer {
    const NAME: &'static str = "DebitTransfer";
    type Rejection = DebitRejection;
    type Reply = ();
    type Context = ();
}

impl Handles<DebitTransfer> for Account {
    fn target(command: &DebitTransfer) -> String {
        command.account_id.to_string()
    }
    fn decide(
        state: &AccountState,
        command: &DebitTransfer,
        _: &Cx<'_>,
    ) -> Result<Vec<AccountEvent>, DebitRejection> {
        let open = state.open_for(&command.requested_by)?;
        if let Some(reason) = &open.frozen {
            return Err(DebitRejection::Frozen { reason: reason.clone() });
        }
        if command.amount > open.balance {
            return Err(DebitRejection::InsufficientFunds {
                balance: open.balance,
                requested: command.amount,
            });
        }
        Ok(vec![AccountEvent::TransferDebited {
            transfer_id: command.transfer_id.clone(),
            amount: command.amount,
            balance_after: open.balance - command.amount,
        }])
    }
    fn reply(_: &AccountState, _: &DebitTransfer) {}
}
