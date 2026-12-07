use alchemy_domain_test::prelude::*;

/// What an account's card shows, as of one change.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum CardEvent {
    CardChanged { customer_id: Str, owner: Str, balance: Int, frozen: bool },
}

/// Every version of an account's card, in order: its latest entry is the card
/// now. Written by the `AccountCards` projection.
#[derive(Debug)]
pub struct AccountCard;

impl Stream for AccountCard {
    const NAME: &'static str = "AccountCard";
    type Event = CardEvent;
}
