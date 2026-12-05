use super::{Account, AccountEvent, AccountState};
use alchemy_domain_test::*;

#[derive(Clone, Debug, PartialEq)]
pub struct FlagAccount {
    pub account_id: String,
    pub risk: u8,
}

impl Command for FlagAccount {
    type Aggregate = Account;
    type Rejection = Never;
    type Reply = ();
    fn target(&self) -> String {
        self.account_id.clone()
    }
}

impl Handles<FlagAccount> for Account {
    fn decide(
        state: &AccountState,
        command: &FlagAccount,
        _: &Cx<'_>,
    ) -> Result<Vec<AccountEvent>, Never> {
        Ok(if state.flagged {
            vec![]
        } else {
            vec![AccountEvent::AccountFlagged { risk: command.risk }]
        })
    }
    fn reply(_: &AccountState, _: &FlagAccount) {}
}
