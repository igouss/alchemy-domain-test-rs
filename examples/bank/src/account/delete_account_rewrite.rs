use super::Account;
use alchemy_domain_test::prelude::*;

/// Removes an account: every event, its state, and the commands scheduled
/// on it. A command sent to it afterwards starts from nothing, at the
/// version it had.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct DeleteAccount;

impl Rewrite for DeleteAccount {
    const NAME: &'static str = "DeleteAccount";
    type Aggregate = Account;

    fn deletes(&self) -> bool {
        true
    }
}
