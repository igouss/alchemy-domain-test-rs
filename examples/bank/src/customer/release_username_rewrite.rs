use super::UsernameClaim;
use alchemy_domain_test::rewrite::Rewrite;
use alchemy_domain_test::{Block, Message};

/// Removes a username's claim, so the name no longer leads to anyone.
#[derive(Clone, Debug, PartialEq, Message, Block)]
pub struct ReleaseUsername;

impl Rewrite for ReleaseUsername {
    type Aggregate = UsernameClaim;
    const DELETES: bool = true;
}
