use super::{Account, AccountEvent, AccountState, Balance, Refusal};
use crate::Cents;
use crate::CurrentActor;
use alchemy_domain_test::prelude::*;

/// Pay money into an account.
#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct DepositMoney {
    pub account_id: Str,
    pub amount: Cents,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum DepositRejection {
    NotOpen,
    NotOwner,
    TooLarge { max: Cents },
}

impl From<Refusal> for DepositRejection {
    fn from(refusal: Refusal) -> DepositRejection {
        match refusal {
            Refusal::NotOpen => DepositRejection::NotOpen,
            Refusal::NotOwner => DepositRejection::NotOwner,
        }
    }
}

impl Command for DepositMoney {
    const NAME: &'static str = "DepositMoney";
    type Rejection = DepositRejection;
    type Reply = Balance;
    type Context = CurrentActor;
}

impl Handles<DepositMoney> for Account {
    fn target(command: &DepositMoney) -> String {
        command.account_id.to_string()
    }
    fn decide(
        state: &AccountState,
        command: &DepositMoney,
        cx: &Cx<'_, CurrentActor>,
    ) -> Result<Vec<AccountEvent>, DepositRejection> {
        let open = state.open_for(cx.context())?;
        let max = Cents::new(10_000);
        if command.amount > max {
            return Err(DepositRejection::TooLarge { max });
        }
        Ok(vec![AccountEvent::MoneyDeposited {
            amount: command.amount,
            balance_after: open.balance + command.amount,
        }])
    }
    fn reply(state: &AccountState, _: &DepositMoney) -> Balance {
        Balance { balance: state.balance() }
    }
}
