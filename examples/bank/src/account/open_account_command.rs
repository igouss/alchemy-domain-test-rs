use super::{Account, AccountEvent, AccountState};
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct OpenAccount {
    pub account_id: Str,
    pub owner: Str,
    /// Never printed in a report.
    pub tax_id: Redacted<Str>,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct AlreadyOpen;

impl Command for OpenAccount {
    const NAME: &'static str = "OpenAccount";
    type Rejection = AlreadyOpen;
    type Reply = ();
}

impl Handles<OpenAccount> for Account {
    fn target(command: &OpenAccount) -> String {
        command.account_id.to_string()
    }
    fn decide(
        state: &AccountState,
        command: &OpenAccount,
        _: &Cx<'_>,
    ) -> Result<Vec<AccountEvent>, AlreadyOpen> {
        match state.owner {
            Some(_) => Err(AlreadyOpen),
            None => Ok(vec![AccountEvent::AccountOpened {
                owner: command.owner.clone(),
                tax_id: command.tax_id.clone(),
            }]),
        }
    }
    fn reply(_: &AccountState, _: &OpenAccount) {}
}
