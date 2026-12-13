use super::{Account, AccountEvent, AccountState, Refusal};
use crate::CurrentActor;
use alchemy_domain_test::{Command, Cx, Handles, Int, Message, Str, Symbolic};

/// Close an empty account.
#[derive(Clone, Debug, PartialEq, Message, Command, Symbolic)]
#[command(context = CurrentActor, rejection = CloseRejection)]
pub struct CloseAccount {
    /// The account to close.
    pub account_id: Str,
}

/// Why an account was not closed.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum CloseRejection {
    /// The account is unopened or closed.
    NotOpen,
    /// A customer asked to close an account another customer owns.
    NotOwner,
    /// Only an empty account can be closed.
    BalanceNotZero {
        /// What the account still holds, in cents.
        balance: Int,
    },
}

impl From<Refusal> for CloseRejection {
    fn from(refusal: Refusal) -> CloseRejection {
        match refusal {
            Refusal::NotOpen => CloseRejection::NotOpen,
            Refusal::NotOwner => CloseRejection::NotOwner,
        }
    }
}

impl Handles<CloseAccount> for Account {
    fn target(command: &CloseAccount) -> String {
        command.account_id.to_string()
    }
    fn decide(
        state: &AccountState,
        _: &CloseAccount,
        cx: &Cx<'_, CurrentActor>,
    ) -> Result<Vec<AccountEvent>, CloseRejection> {
        let open = state.open_for(cx.context())?;
        if open.balance != 0 {
            return Err(CloseRejection::BalanceNotZero { balance: open.balance });
        }
        Ok(vec![AccountEvent::AccountClosed])
    }
    fn reply(_: &AccountState, _: &CloseAccount) {}
}
