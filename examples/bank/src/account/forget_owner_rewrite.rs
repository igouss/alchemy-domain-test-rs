use super::{Account, AccountEvent};
use alchemy_domain_test::prelude::*;

/// Removes an owner's name from the accounts they opened, as an erasure
/// request asks. What the account did stays.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct ForgetOwner {
    pub owner: Str,
}

impl Rewrite for ForgetOwner {
    const NAME: &'static str = "ForgetOwner";
    type Aggregate = Account;
    const CHANGES: Variants<AccountEvent> = variants![
        AccountEvent::AccountOpened,
        AccountEvent::BalanceBroughtForward
    ];

    fn event(&self, event: &AccountEvent, _: &Envelope<'_>) -> Option<AccountEvent> {
        match event {
            AccountEvent::AccountOpened { owner, tax_id } if *owner == self.owner => {
                Some(AccountEvent::AccountOpened {
                    owner: Str::default(),
                    tax_id: tax_id.clone(),
                })
            }
            AccountEvent::BalanceBroughtForward {
                owner: Some(owner),
                balance,
                flagged,
            } if *owner == self.owner => Some(AccountEvent::BalanceBroughtForward {
                owner: Some(Str::default()),
                balance: *balance,
                flagged: *flagged,
            }),
            other => Some(other.clone()),
        }
    }
}
