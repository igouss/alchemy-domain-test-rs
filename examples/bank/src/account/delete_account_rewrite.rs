use super::Account;
use alchemy_domain_test::rewrite::Rewrite;
use alchemy_domain_test::{Block, Message};

/// Removes an account: every event, its state, and the commands scheduled
/// on it. A command sent to it afterwards starts from nothing, at the
/// version it had.
#[derive(Clone, Debug, PartialEq, Message, Block)]
pub struct DeleteAccount;

impl Rewrite for DeleteAccount {
    type Aggregate = Account;

    const DELETES: bool = true;
}
