use super::{NotOwner, must_own};
use crate::CurrentActor;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::projection::Entry;
use alchemy_domain_test::read::{ReadRequest, ValidatesStream};

/// What an account's card shows, as of one change.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum CardEvent {
    CardChanged { customer_id: Str, owner: Str, balance: Int, frozen: bool },
}

/// Every version of an account's card, in order: its latest entry is the card
/// now. Written by the `AccountCards` projection. Its owner and agents read it.
#[derive(Debug)]
pub struct AccountCard;

impl Stream for AccountCard {
    const NAME: &'static str = "AccountCard";
    type Event = CardEvent;
    type Context = CurrentActor;
    type Rejection = NotOwner;
}

/// Judged on the latest card: only its owner (or an agent) reads it.
impl ValidatesStream<AccountCard> for AccountCard {
    fn validate(
        &self,
        read: &ReadRequest<'_, CurrentActor>,
        latest: Option<&Entry<AccountCard>>,
    ) -> Result<(), NotOwner> {
        let owner = latest.map(|entry| {
            let CardEvent::CardChanged { customer_id, .. } = &entry.event;
            customer_id
        });
        must_own(read.context(), owner)
    }
}
