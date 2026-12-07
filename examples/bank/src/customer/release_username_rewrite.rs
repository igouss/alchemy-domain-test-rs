use super::UsernameClaim;
use alchemy_domain_test::prelude::*;

/// Removes a username's claim, so the name no longer leads to anyone.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct ReleaseUsername;

impl Rewrite for ReleaseUsername {
    const NAME: &'static str = "ReleaseUsername";
    type Aggregate = UsernameClaim;
    const DELETES: bool = true;
}
