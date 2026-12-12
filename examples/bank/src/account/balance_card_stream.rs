use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum BalanceCardEvent {
    BalanceChanged { balance: Int, movements: u32 },
}

/// Every balance an account moved to, in order, each numbered by its
/// movement. Written by the `BalanceCards` projection.
#[derive(Debug)]
pub struct BalanceCard;

impl Stream for BalanceCard {
    const NAME: &'static str = "BalanceCard";
    type Event = BalanceCardEvent;
    type Context = ();
    type Rejection = Never;
}
