use super::{Account, AccountEvent, AccountState, Balance, Refusal};
use crate::Cents;
use crate::CurrentActor;
use alchemy_domain_test::prelude::*;

/// How much an account may withdraw in a day.
pub const DAILY_LIMIT: Int = Int::new(100_000);

/// Take money out of an account, within its balance and the daily limit.
#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct WithdrawMoney {
    pub account_id: Str,
    pub amount: Cents,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum WithdrawRejection {
    NotOpen,
    NotOwner,
    Frozen { reason: Str },
    InsufficientFunds { balance: Int, requested: Cents },
    DailyLimitExceeded { remaining: Int },
}

impl From<Refusal> for WithdrawRejection {
    fn from(refusal: Refusal) -> WithdrawRejection {
        match refusal {
            Refusal::NotOpen => WithdrawRejection::NotOpen,
            Refusal::NotOwner => WithdrawRejection::NotOwner,
        }
    }
}

impl Command for WithdrawMoney {
    const NAME: &'static str = "WithdrawMoney";
    type Rejection = WithdrawRejection;
    type Reply = Balance;
    type Context = CurrentActor;
}

impl Handles<WithdrawMoney> for Account {
    fn target(command: &WithdrawMoney) -> String {
        command.account_id.to_string()
    }
    fn decide(
        state: &AccountState,
        command: &WithdrawMoney,
        cx: &Cx<'_, CurrentActor>,
    ) -> Result<Vec<AccountEvent>, WithdrawRejection> {
        // What a trace of the withdrawal shows: the amount asked for and the
        // balance it was decided on. Read only when a story records it.
        cx.annotate("account.amount", command.amount.get());
        let open = state.open_for(cx.context())?;
        cx.annotate("account.balance", open.balance);
        if let Some(reason) = &open.frozen {
            return Err(WithdrawRejection::Frozen { reason: reason.clone() });
        }
        if command.amount > open.balance {
            return Err(WithdrawRejection::InsufficientFunds {
                balance: open.balance,
                requested: command.amount,
            });
        }
        let used = open.today.withdrawn_on(cx.now());
        if used + command.amount > DAILY_LIMIT {
            return Err(WithdrawRejection::DailyLimitExceeded { remaining: DAILY_LIMIT - used });
        }
        Ok(vec![AccountEvent::MoneyWithdrawn {
            amount: command.amount,
            balance_after: open.balance - command.amount,
        }])
    }
    fn reply(state: &AccountState, _: &WithdrawMoney) -> Balance {
        Balance { balance: state.balance() }
    }
}
