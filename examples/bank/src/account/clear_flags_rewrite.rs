use super::{Account, AccountEvent};
use alchemy_domain_test::prelude::*;

/// Removes the flags fraud screening raised on an account in error: the
/// events go, and leave gaps in the account's sequence numbers.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct ClearFlags;

impl Rewrite for ClearFlags {
    const NAME: &'static str = "ClearFlags";
    type Aggregate = Account;
    const CHANGES: Variants<AccountEvent> = variants![AccountEvent::AccountFlagged];

    fn event(&self, event: &AccountEvent, _: &Envelope<'_>) -> Option<AccountEvent> {
        match event {
            AccountEvent::AccountFlagged { .. } => None,
            other => Some(other.clone()),
        }
    }
}
