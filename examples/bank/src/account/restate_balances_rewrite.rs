use super::{Account, AccountEvent};
use alchemy_domain_test::prelude::*;

/// Corrects the balance recorded after every movement of an account. A
/// correction that would overdraw the account is refused.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct RestateBalances {
    pub balance_after: Int,
}

impl Rewrite for RestateBalances {
    const NAME: &'static str = "RestateBalances";
    type Aggregate = Account;
    const CHANGES: Variants<AccountEvent> =
        variants![AccountEvent::MoneyDeposited, AccountEvent::MoneyWithdrawn];

    fn event(&self, event: &AccountEvent, _: &Envelope<'_>) -> Option<AccountEvent> {
        Some(match event {
            AccountEvent::MoneyDeposited { amount, .. } => AccountEvent::MoneyDeposited {
                amount: *amount,
                balance_after: self.balance_after,
            },
            AccountEvent::MoneyWithdrawn { amount, .. } => AccountEvent::MoneyWithdrawn {
                amount: *amount,
                balance_after: self.balance_after,
            },
            other => other.clone(),
        })
    }
}
