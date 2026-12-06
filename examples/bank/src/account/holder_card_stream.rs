use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum HolderCardEvent {
    CardChanged { owner: Str, balance: Int },
}

/// The card a holder is shown: who holds the account, and its balance.
/// Written by the `HolderCards` projection.
#[derive(Debug)]
pub struct HolderCard;

impl Stream for HolderCard {
    const NAME: &'static str = "HolderCard";
    type Event = HolderCardEvent;
}
