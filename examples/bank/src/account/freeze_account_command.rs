use super::{Account, AccountEvent, AccountState, Refusal};
use crate::CurrentActor;
use alchemy_domain_test::{Command, Cx, Handles, Message};

/// Stop money leaving an account. Freezing a frozen account records nothing.
#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(context = CurrentActor, rejection = FreezeRejection)]
pub struct FreezeAccount {
    /// The account to freeze.
    pub account_id: String,
    /// Why, as `AccountFrozen` records it and every later refusal of money out repeats it.
    pub reason: String,
}

/// Why an account was not frozen.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum FreezeRejection {
    /// The account is unopened or closed.
    NotOpen,
    /// A customer asked to freeze an account another customer owns.
    NotOwner,
}

impl From<Refusal> for FreezeRejection {
    fn from(refusal: Refusal) -> FreezeRejection {
        match refusal {
            Refusal::NotOpen => FreezeRejection::NotOpen,
            Refusal::NotOwner => FreezeRejection::NotOwner,
        }
    }
}

impl Handles<FreezeAccount> for Account {
    fn target(command: &FreezeAccount) -> String {
        command.account_id.clone()
    }
    fn decide(
        state: &AccountState,
        command: &FreezeAccount,
        cx: &Cx<'_, CurrentActor>,
    ) -> Result<Vec<AccountEvent>, FreezeRejection> {
        let by = cx.context();
        Ok(match state.open_for(by)?.frozen {
            Some(_) => vec![],
            None => {
                vec![AccountEvent::AccountFrozen { reason: command.reason.clone(), by: by.clone() }]
            }
        })
    }
}
