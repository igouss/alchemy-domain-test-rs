use super::{Account, AccountEvent};
use alchemy_domain_test::message::Variants;
use alchemy_domain_test::rewrite::Rewrite;
use alchemy_domain_test::{Block, Envelope, Int, Message, variants};

/// Corrects the balance recorded after every movement of an account. A
/// correction that would overdraw the account is refused.
#[derive(Clone, Debug, PartialEq, Message, Block)]
pub struct RestateBalances {
    /// The balance every deposit and withdrawal is to record instead, in cents.
    pub balance_after: Int,
}

impl Rewrite for RestateBalances {
    type Aggregate = Account;
    const CHANGES: Variants<AccountEvent> =
        variants![AccountEvent::MoneyDeposited, AccountEvent::MoneyWithdrawn];

    fn event(&self, event: &AccountEvent, _: &Envelope<'_>) -> Option<AccountEvent> {
        Some(match event {
            AccountEvent::MoneyDeposited { amount, .. } => {
                AccountEvent::MoneyDeposited { amount: *amount, balance_after: self.balance_after }
            }
            AccountEvent::MoneyWithdrawn { amount, .. } => {
                AccountEvent::MoneyWithdrawn { amount: *amount, balance_after: self.balance_after }
            }
            other => other.clone(),
        })
    }
}
