use super::{Account, AccountEvent, AccountState};
use alchemy_domain_test::*;

#[derive(Clone, Debug, PartialEq)]
pub struct OpenAccount {
    pub account_id: String,
    pub owner: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AlreadyOpen;

impl Command for OpenAccount {
    type Aggregate = Account;
    type Rejection = AlreadyOpen;
    type Reply = ();
    fn target(&self) -> String {
        self.account_id.clone()
    }
}

impl Handles<OpenAccount> for Account {
    fn decide(
        state: &AccountState,
        command: &OpenAccount,
        _: &Cx<'_>,
    ) -> Result<Vec<AccountEvent>, AlreadyOpen> {
        match state.owner {
            Some(_) => Err(AlreadyOpen),
            None => Ok(vec![AccountEvent::AccountOpened {
                owner: command.owner.clone(),
            }]),
        }
    }
    fn reply(_: &AccountState, _: &OpenAccount) {}
}
