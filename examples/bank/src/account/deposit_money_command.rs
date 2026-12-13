use super::{Account, AccountEvent, AccountState, Balance, Refusal};
use crate::Cents;
use crate::CurrentActor;
use alchemy_domain_test::{Command, Cx, Handles, Message, Replies, Str, Symbolic};

/// Pay money into an account.
#[derive(Clone, Debug, PartialEq, Message, Command, Symbolic)]
#[command(context = CurrentActor, rejection = DepositRejection, reply = Balance)]
pub struct DepositMoney {
    /// The account to pay into.
    pub account_id: Str,
    /// How much to pay in, in cents.
    pub amount: Cents,
}

/// Why a deposit was refused.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum DepositRejection {
    /// The account is unopened or closed.
    NotOpen,
    /// A customer paid into an account another customer owns.
    NotOwner,
    /// The amount is more than one deposit may be.
    TooLarge {
        /// The most one deposit may be, in cents.
        max: Cents,
    },
}

impl From<Refusal> for DepositRejection {
    fn from(refusal: Refusal) -> DepositRejection {
        match refusal {
            Refusal::NotOpen => DepositRejection::NotOpen,
            Refusal::NotOwner => DepositRejection::NotOwner,
        }
    }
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
}

impl Replies<DepositMoney> for Account {
    fn reply(state: &AccountState, _: &DepositMoney) -> Balance {
        Balance { balance: state.balance() }
    }
}
