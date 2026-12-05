use super::{Account, AccountEvent, AccountState, Balance};
use alchemy_domain_test::*;

#[derive(Clone, Debug, PartialEq)]
pub struct DepositMoney {
    pub account_id: String,
    pub amount: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DepositRejection {
    TooLarge { max: i64 },
    AccountFrozen,
}

impl Command for DepositMoney {
    type Aggregate = Account;
    type Rejection = DepositRejection;
    type Reply = Balance;
    fn target(&self) -> String {
        self.account_id.clone()
    }
}

impl Handles<DepositMoney> for Account {
    fn decide(
        state: &AccountState,
        command: &DepositMoney,
        _: &Cx<'_>,
    ) -> Result<Vec<AccountEvent>, DepositRejection> {
        if command.amount > 10_000 {
            return Err(DepositRejection::TooLarge { max: 10_000 });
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
