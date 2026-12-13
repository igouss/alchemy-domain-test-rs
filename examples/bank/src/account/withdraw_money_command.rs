use super::{Account, AccountEvent, AccountState, Balance, Refusal};
use crate::Cents;
use crate::CurrentActor;
use alchemy_domain_test::{Command, Cx, Handles, Int, Message, Replies, Str, Symbolic};

/// How much an account may withdraw in a day.
pub const DAILY_LIMIT: Int = Int::new(100_000);

/// Take money out of an account, within its balance and the daily limit.
#[derive(Clone, Debug, PartialEq, Message, Command, Symbolic)]
#[command(context = CurrentActor, rejection = WithdrawRejection, reply = Balance)]
pub struct WithdrawMoney {
    /// The account to take money out of.
    pub account_id: Str,
    /// How much to take out, in cents.
    pub amount: Cents,
}

/// Why a withdrawal was refused.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum WithdrawRejection {
    /// The account is unopened or closed.
    NotOpen,
    /// A customer withdrew from an account another customer owns.
    NotOwner,
    /// The account is frozen: no money leaves it.
    Frozen {
        /// Why it was frozen, as `AccountFrozen` recorded it.
        reason: Str,
    },
    /// The account holds less than the amount asked for.
    InsufficientFunds {
        /// What the account holds, in cents.
        balance: Int,
        /// What the withdrawal asked to take out, in cents.
        requested: Cents,
    },
    /// The withdrawal would take the day's total over `DAILY_LIMIT`.
    DailyLimitExceeded {
        /// What may still be withdrawn today, in cents.
        remaining: Int,
    },
}

impl From<Refusal> for WithdrawRejection {
    fn from(refusal: Refusal) -> WithdrawRejection {
        match refusal {
            Refusal::NotOpen => WithdrawRejection::NotOpen,
            Refusal::NotOwner => WithdrawRejection::NotOwner,
        }
    }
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
}

impl Replies<WithdrawMoney> for Account {
    fn reply(state: &AccountState, _: &WithdrawMoney) -> Balance {
        Balance { balance: state.balance() }
    }
}
