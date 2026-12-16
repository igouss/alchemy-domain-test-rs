use alchemy_domain_test::Message;
use alchemy_domain_test::stream::Stream;

/// One entry of an account's `BalanceCard`: the balance one movement left it with.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum BalanceCardEvent {
    /// The account's balance moved.
    BalanceChanged {
        /// The balance after the movement, in cents.
        balance: i64,
        /// The movement's number: its input's position in the account's input log.
        movements: u32,
    },
}

/// Every balance an account moved to, in order, each numbered by its
/// movement. Written by the `BalanceCards` projection.
#[derive(Debug, Stream)]
#[stream(event = BalanceCardEvent)]
pub struct BalanceCard;
