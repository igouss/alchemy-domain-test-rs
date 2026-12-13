use super::{Account, AccountEvent, AccountState};
use crate::CurrentActor;
use alchemy_domain_test::{Command, Cx, Handles, Message, Str, Symbolic};

/// Reassign an account to another customer.
#[derive(Clone, Debug, PartialEq, Message, Command, Symbolic)]
#[command(context = CurrentActor, rejection = ChangeOwnerRejection)]
pub struct ChangeOwner {
    /// The account to reassign.
    pub account_id: Str,
    /// The customer who is to own it.
    pub customer_id: Str,
}

/// Why an account was not reassigned.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum ChangeOwnerRejection {
    /// The account is unopened or closed.
    NotOpen,
    /// Only support agents may reassign accounts.
    NotPermitted,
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
