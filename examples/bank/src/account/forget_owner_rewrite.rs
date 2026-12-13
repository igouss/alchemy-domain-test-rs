use super::{Account, AccountEvent, AccountState, Open};
use alchemy_domain_test::message::Variants;
use alchemy_domain_test::rewrite::Rewrite;
use alchemy_domain_test::{Block, Envelope, Message, Str, variants};

/// Removes a customer's name from the accounts they opened, as an erasure
/// request asks. What the account did stays.
#[derive(Clone, Debug, PartialEq, Message, Block)]
pub struct ForgetOwner {
    /// The customer whose name to remove from the accounts they opened.
    pub customer_id: Str,
}

impl Rewrite for ForgetOwner {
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
