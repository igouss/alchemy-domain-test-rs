use super::{Account, AccountEvent, AccountState, Refusal};
use crate::CurrentActor;
use alchemy_domain_test::prelude::*;

/// Close an empty account.
#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct CloseAccount {
    pub account_id: Str,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum CloseRejection {
    NotOpen,
    NotOwner,
    /// Only an empty account can be closed.
    BalanceNotZero {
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

impl Command for CloseAccount {
    const NAME: &'static str = "CloseAccount";
    type Rejection = CloseRejection;
    type Reply = ();
    type Context = CurrentActor;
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
