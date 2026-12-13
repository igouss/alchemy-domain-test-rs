use super::{NotOwner, must_own};
use crate::CurrentActor;
use alchemy_domain_test::read::{ReadRequest, Validates};
use alchemy_domain_test::stream::{Entry, Stream};
use alchemy_domain_test::{Int, Message, Str};

/// What an account's card shows, as of one change.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum CardEvent {
    /// The card as the account's summary reads after one change.
    CardChanged {
        /// The customer who owns the account: the one customer who may read the card.
        customer_id: Str,
        /// The holder's name: a summary with none writes no card.
        owner: Str,
        /// What the account holds, in cents.
        balance: Int,
        /// Whether the account is frozen.
        frozen: bool,
    },
}

/// Every version of an account's card, in order: its latest entry is the card
/// now. Written by the `AccountCards` projection. Its owner and agents read it.
#[derive(Debug, Stream)]
#[stream(event = CardEvent, context = CurrentActor, rejection = NotOwner)]
pub struct AccountCard;

/// Judged on the latest card: only its owner (or an agent) reads it.
impl Validates<Entry<AccountCard>> for AccountCard {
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
