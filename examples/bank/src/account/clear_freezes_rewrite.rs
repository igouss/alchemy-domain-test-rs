use super::{Account, AccountEvent};
use alchemy_domain_test::message::Variants;
use alchemy_domain_test::rewrite::Rewrite;
use alchemy_domain_test::{Block, Envelope, Message, variants};

/// Removes the freezes fraud review put on an account in error: the events
/// go, and leave gaps in the account's sequence numbers.
#[derive(Clone, Debug, PartialEq, Message, Block)]
pub struct ClearFreezes;

impl Rewrite for ClearFreezes {
    type Aggregate = Account;
    const CHANGES: Variants<AccountEvent> = variants![AccountEvent::AccountFrozen];

    fn event(&self, event: &AccountEvent, _: &Envelope<'_>) -> Option<AccountEvent> {
        match event {
            AccountEvent::AccountFrozen { .. } => None,
            other => Some(other.clone()),
        }
    }
}
