use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum CardEvent {
    BalanceChanged { balance: Int, movements: u32 },
}

/// Every version of an account's card, in order: its latest entry is the card
/// now. Written by the `AccountCards` projection.
#[derive(Debug)]
pub struct AccountCard;

impl Stream for AccountCard {
    const NAME: &'static str = "AccountCard";
    type Event = CardEvent;
}
