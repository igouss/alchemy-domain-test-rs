use super::{Account, AccountEvent, AccountState};
use crate::Cents;
use alchemy_domain_test::{Command, Cx, Handles, Message, Str, Symbolic};
use std::convert::Infallible;

/// Money a payment processor settled on an account. It reports a fact that
/// already happened, so it never rejects: an account no longer open records
/// it for `SettlementRefund` to return.
#[derive(Clone, Debug, PartialEq, Message, Command, Symbolic)]
pub struct RecordSettlement {
    /// The account the money settled on.
    pub account_id: Str,
    /// The processor's id of the settlement.
    pub settlement_id: Str,
    /// How much settled, in cents.
    pub amount: Cents,
}

impl Handles<RecordSettlement> for Account {
    fn target(command: &RecordSettlement) -> String {
        command.account_id.to_string()
    }
    fn decide(
        state: &AccountState,
        command: &RecordSettlement,
        _: &Cx<'_>,
    ) -> Result<Vec<AccountEvent>, Infallible> {
        let (settlement_id, amount) = (command.settlement_id.clone(), command.amount);
        Ok(vec![match state {
            AccountState::Open(open) => AccountEvent::SettlementReceived {
                settlement_id,
                amount,
                balance_after: open.balance + amount,
            },
            AccountState::Unopened | AccountState::Closed => {
                AccountEvent::SettlementOnClosedAccount { settlement_id, amount }
            }
        }])
    }
    fn reply(_: &AccountState, _: &RecordSettlement) {}
}
