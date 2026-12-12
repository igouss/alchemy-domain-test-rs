use super::{Account, AccountEvent, AccountState};
use crate::CurrentActor;
use alchemy_domain_test::prelude::*;

/// Open an account for the customer who sends it. The client picks its id.
#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct OpenAccount {
    pub account_id: Str,
    pub owner: Str,
    /// Never printed in a report.
    pub tax_id: Redacted<Str>,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum OpenRejection {
    /// The account id is taken.
    AlreadyOpen,
    /// Only a customer opens an account, for themselves.
    NotACustomer,
}

impl Command for OpenAccount {
    const NAME: &'static str = "OpenAccount";
    type Rejection = OpenRejection;
    type Reply = ();
    type Context = CurrentActor;
}

impl Handles<OpenAccount> for Account {
    fn target(command: &OpenAccount) -> String {
        command.account_id.to_string()
    }
    fn decide(
        state: &AccountState,
        command: &OpenAccount,
        cx: &Cx<'_, CurrentActor>,
    ) -> Result<Vec<AccountEvent>, OpenRejection> {
        if !matches!(state, AccountState::Unopened) {
            return Err(OpenRejection::AlreadyOpen);
        }
        let CurrentActor::Customer(customer_id) = cx.context() else {
            return Err(OpenRejection::NotACustomer);
        };
        Ok(vec![AccountEvent::AccountOpened {
            customer_id: customer_id.clone(),
            owner: command.owner.clone(),
            tax_id: command.tax_id.clone(),
        }])
    }
    fn reply(_: &AccountState, _: &OpenAccount) {}
}
