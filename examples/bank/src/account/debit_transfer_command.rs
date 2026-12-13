use super::{Account, AccountEvent, AccountState, Refusal};
use crate::Cents;
use crate::CurrentActor;
use alchemy_domain_test::{Command, Cx, Handles, Int, Message, Str, Symbolic};

/// Take a transfer's amount out of the source account, if the transfer's
/// requester may. Sent by `ExecuteTransfer`: who requested the transfer is
/// a fact recorded on it, so it is input rather than who sends.
#[derive(Clone, Debug, PartialEq, Message, Command, Symbolic)]
#[command(rejection = DebitRejection)]
pub struct DebitTransfer {
    /// The transfer's source account, to take the money from.
    pub account_id: Str,
    /// The transfer the money belongs to.
    pub transfer_id: Str,
    /// How much to take out, in cents.
    pub amount: Cents,
    /// Who requested the transfer: a customer may only debit an account they own.
    pub requested_by: CurrentActor,
}

/// Why a transfer's source refused the debit: `TransferRefused::reason` words it for the
/// Transfer.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum DebitRejection {
    /// The source account is unopened or closed.
    NotOpen,
    /// A customer requested a transfer out of an account another customer owns.
    NotOwner,
    /// The source account is frozen: no money leaves it.
    Frozen {
        /// Why it was frozen, as `AccountFrozen` recorded it.
        reason: Str,
    },
    /// The source account holds less than the transfer moves.
    InsufficientFunds {
        /// What the account holds, in cents.
        balance: Int,
        /// What the transfer asked to take out, in cents.
        requested: Cents,
    },
}

impl From<Refusal> for DebitRejection {
    fn from(refusal: Refusal) -> DebitRejection {
        match refusal {
            Refusal::NotOpen => DebitRejection::NotOpen,
            Refusal::NotOwner => DebitRejection::NotOwner,
        }
    }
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
