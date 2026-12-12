use super::{Account, AccountEvent, AccountState};
use crate::Cents;
use alchemy_domain_test::prelude::*;

/// Money a payment processor settled on an account. It reports a fact that
/// already happened, so it never rejects: an account no longer open records
/// it for `SettlementRefund` to return.
#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct RecordSettlement {
    pub account_id: Str,
    pub settlement_id: Str,
    pub amount: Cents,
}

impl Command for RecordSettlement {
    const NAME: &'static str = "RecordSettlement";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}

impl Handles<RecordSettlement> for Account {
    fn target(command: &RecordSettlement) -> String {
        command.account_id.to_string()
    }
    fn decide(
        state: &AccountState,
        command: &RecordSettlement,
        _: &Cx<'_>,
    ) -> Result<Vec<AccountEvent>, Never> {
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
