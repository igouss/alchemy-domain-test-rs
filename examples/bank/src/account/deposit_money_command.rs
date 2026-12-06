use super::{Account, AccountEvent, AccountState, Balance};
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct DepositMoney {
    pub account_id: Str,
    pub amount: Int,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum DepositRejection {
    TooLarge { max: Int },
    AccountFrozen,
}

impl Command for DepositMoney {
    const NAME: &'static str = "DepositMoney";
    type Rejection = DepositRejection;
    type Reply = Balance;
}

impl Handles<DepositMoney> for Account {
    fn target(command: &DepositMoney) -> String {
        command.account_id.to_string()
    }
    fn decide(
        state: &AccountState,
        command: &DepositMoney,
        _: &Cx<'_>,
    ) -> Result<Vec<AccountEvent>, DepositRejection> {
        if command.amount > 10_000 {
            return Err(DepositRejection::TooLarge { max: 10_000.into() });
        }
        if state.flagged {
            return Err(DepositRejection::AccountFrozen);
        }
        Ok(vec![AccountEvent::MoneyDeposited {
            amount: command.amount,
            balance_after: state.balance + command.amount,
        }])
    }
    fn reply(state: &AccountState, _: &DepositMoney) -> Balance {
        Balance {
            balance: state.balance,
        }
    }
}
