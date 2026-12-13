use super::{Account, AccountEvent, AccountState};
use crate::Cents;
use alchemy_domain_test::{Command, Cx, Handles, Message, Str, Symbolic};

/// Pay a transfer's amount into the destination account.
#[derive(Clone, Debug, PartialEq, Message, Command, Symbolic)]
#[command(rejection = NotOpen)]
pub struct CreditTransfer {
    /// The transfer's destination account, to pay into.
    pub account_id: Str,
    /// The transfer the money belongs to.
    pub transfer_id: Str,
    /// How much to pay in, in cents.
    pub amount: Cents,
}

/// The account is not open.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct NotOpen;

impl Handles<CreditTransfer> for Account {
    fn target(command: &CreditTransfer) -> String {
        command.account_id.to_string()
    }
    fn decide(
        state: &AccountState,
        command: &CreditTransfer,
        _: &Cx<'_>,
    ) -> Result<Vec<AccountEvent>, NotOpen> {
        let AccountState::Open(open) = state else {
            return Err(NotOpen);
        };
        Ok(vec![AccountEvent::TransferCredited {
            transfer_id: command.transfer_id.clone(),
            amount: command.amount,
            balance_after: open.balance + command.amount,
        }])
    }
    fn reply(_: &AccountState, _: &CreditTransfer) {}
}
