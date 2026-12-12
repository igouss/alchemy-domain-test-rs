use super::{Account, AccountEvent, AccountState, Refusal};
use crate::CurrentActor;
use alchemy_domain_test::prelude::*;

/// Stop money leaving an account. Freezing a frozen account records nothing.
#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct FreezeAccount {
    pub account_id: Str,
    pub reason: Str,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum FreezeRejection {
    NotOpen,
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

impl Command for FreezeAccount {
    const NAME: &'static str = "FreezeAccount";
    type Rejection = FreezeRejection;
    type Reply = ();
    type Context = CurrentActor;
}

impl Handles<FreezeAccount> for Account {
    fn target(command: &FreezeAccount) -> String {
        command.account_id.to_string()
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
    fn reply(_: &AccountState, _: &FreezeAccount) {}
}
