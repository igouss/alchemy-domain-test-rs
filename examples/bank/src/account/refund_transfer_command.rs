use super::{Account, AccountEvent, AccountState};
use crate::Cents;
use alchemy_domain_test::{Command, Cx, Handles, Message, Str, Symbolic};
use std::convert::Infallible;

/// Pay a debited transfer back. It reports a fact that already happened, so
/// it never rejects: an account no longer open records the refund stranded.
#[derive(Clone, Debug, PartialEq, Message, Command, Symbolic)]
pub struct RefundTransfer {
    /// The transfer's source account, which the transfer debited.
    pub account_id: Str,
    /// The transfer whose debit to pay back.
    pub transfer_id: Str,
    /// How much to pay back, in cents: what was debited.
    pub amount: Cents,
}

impl Handles<RefundTransfer> for Account {
    fn target(command: &RefundTransfer) -> String {
        command.account_id.to_string()
    }
    fn decide(
        state: &AccountState,
        command: &RefundTransfer,
        _: &Cx<'_>,
    ) -> Result<Vec<AccountEvent>, Infallible> {
        let (transfer_id, amount) = (command.transfer_id.clone(), command.amount);
        Ok(vec![match state {
            AccountState::Open(open) => AccountEvent::TransferRefunded {
                transfer_id,
                amount,
                balance_after: open.balance + amount,
            },
            AccountState::Unopened | AccountState::Closed => {
                AccountEvent::RefundStranded { transfer_id, amount }
            }
        }])
    }
    fn reply(_: &AccountState, _: &RefundTransfer) {}
}
