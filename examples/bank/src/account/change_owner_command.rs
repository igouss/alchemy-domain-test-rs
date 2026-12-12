use super::{Account, AccountEvent, AccountState};
use crate::CurrentActor;
use alchemy_domain_test::prelude::*;

/// Reassign an account to another customer.
#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct ChangeOwner {
    pub account_id: Str,
    pub customer_id: Str,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum ChangeOwnerRejection {
    NotOpen,
    /// Only support agents may reassign accounts.
    NotPermitted,
}

impl Command for ChangeOwner {
    const NAME: &'static str = "ChangeOwner";
    type Rejection = ChangeOwnerRejection;
    type Reply = ();
    type Context = CurrentActor;
}

impl Handles<ChangeOwner> for Account {
    fn target(command: &ChangeOwner) -> String {
        command.account_id.to_string()
    }
    fn decide(
        state: &AccountState,
        command: &ChangeOwner,
        cx: &Cx<'_, CurrentActor>,
    ) -> Result<Vec<AccountEvent>, ChangeOwnerRejection> {
        let AccountState::Open(open) = state else {
            return Err(ChangeOwnerRejection::NotOpen);
        };
        let by = cx.context();
        if !matches!(by, CurrentActor::Agent(_)) {
            return Err(ChangeOwnerRejection::NotPermitted);
        }
        Ok(vec![AccountEvent::OwnerChanged {
            previous: open.customer_id.clone(),
            customer_id: command.customer_id.clone(),
            by: by.clone(),
        }])
    }
    fn reply(_: &AccountState, _: &ChangeOwner) {}
}
