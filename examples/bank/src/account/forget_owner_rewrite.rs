use super::{Account, AccountEvent, AccountState, Open};
use alchemy_domain_test::prelude::*;

/// Removes a customer's name from the accounts they opened, as an erasure
/// request asks. What the account did stays.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct ForgetOwner {
    pub customer_id: Str,
}

impl Rewrite for ForgetOwner {
    const NAME: &'static str = "ForgetOwner";
    type Aggregate = Account;
    const CHANGES: Variants<AccountEvent> =
        variants![AccountEvent::AccountOpened, AccountEvent::BalanceBroughtForward];

    fn event(&self, event: &AccountEvent, _: &Envelope<'_>) -> Option<AccountEvent> {
        Some(match event {
            AccountEvent::AccountOpened { customer_id, tax_id, .. }
                if *customer_id == self.customer_id =>
            {
                AccountEvent::AccountOpened {
                    customer_id: customer_id.clone(),
                    owner: Str::default(),
                    tax_id: tax_id.clone(),
                }
            }
            AccountEvent::BalanceBroughtForward { account: AccountState::Open(open) }
                if open.customer_id == self.customer_id =>
            {
                AccountEvent::BalanceBroughtForward {
                    account: AccountState::Open(Open { owner: Str::default(), ..open.clone() }),
                }
            }
            other => other.clone(),
        })
    }
}
