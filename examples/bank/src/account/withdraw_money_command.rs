use super::{Account, AccountEvent, AccountState, Balance};
use crate::CurrentActor;
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct WithdrawMoney {
    pub account_id: Str,
    pub amount: Int,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum WithdrawRejection {
    InsufficientFunds { balance: Int, requested: Int },
    NotOwner,
}

impl Command for WithdrawMoney {
    const NAME: &'static str = "WithdrawMoney";
    type Rejection = WithdrawRejection;
    type Reply = Balance;
}

impl Handles<WithdrawMoney> for Account {
    fn target(command: &WithdrawMoney) -> String {
        command.account_id.to_string()
    }
    fn decide(
        state: &AccountState,
        command: &WithdrawMoney,
        cx: &Cx<'_>,
    ) -> Result<Vec<AccountEvent>, WithdrawRejection> {
        // What a trace of the withdrawal shows: the amount asked for and the
        // balance it was decided on. Read only when a story records it.
        cx.annotate("account.amount", command.amount);
        cx.annotate("account.balance", state.balance);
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
