use super::{Account, AccountEvent, AccountState};
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct FlagAccount {
    pub account_id: Str,
    /// A risk score from 0 to 255: an `Int` a proof keeps in that range.
    #[symbolic(range = 0..=255)]
    pub risk: Int,
}

impl Command for FlagAccount {
    const NAME: &'static str = "FlagAccount";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<FlagAccount> for Account {
    fn target(command: &FlagAccount) -> String {
        command.account_id.to_string()
    }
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
