use super::{Account, AccountEvent, AccountState, Balance};
use crate::support::CurrentActor;
use alchemy_domain_test::*;

#[derive(Clone, Debug, PartialEq)]
pub struct WithdrawMoney {
    pub account_id: String,
    pub amount: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WithdrawRejection {
    InsufficientFunds { balance: i64, requested: i64 },
    NotOwner,
}

impl Command for WithdrawMoney {
    type Aggregate = Account;
    type Rejection = WithdrawRejection;
    type Reply = Balance;
    fn target(&self) -> String {
        self.account_id.clone()
    }
}

impl Handles<WithdrawMoney> for Account {
    fn decide(
        state: &AccountState,
        command: &WithdrawMoney,
        cx: &Cx<'_>,
    ) -> Result<Vec<AccountEvent>, WithdrawRejection> {
        if let Some(CurrentActor::Customer(customer)) = cx.get::<CurrentActor>()
            && state.owner.as_ref() != Some(customer)
        {
            return Err(WithdrawRejection::NotOwner);
        }
        if command.amount > state.balance {
            return Err(WithdrawRejection::InsufficientFunds {
                balance: state.balance,
                requested: command.amount,
            });
        }
        Ok(vec![AccountEvent::MoneyWithdrawn {
            amount: command.amount,
            balance_after: state.balance - command.amount,
        }])
    }
    fn reply(state: &AccountState, _: &WithdrawMoney) -> Balance {
        Balance {
            balance: state.balance,
        }
    }
}
