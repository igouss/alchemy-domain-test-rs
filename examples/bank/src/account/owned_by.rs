use super::AccountEvent;
use alchemy_domain_test::{Message, Str};

/// Who owns the account a view's key is about: the customer who opened it,
/// or the one it changed hands to. A view keeps it to judge who reads it.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct OwnedBy {
    /// The customer who owns the account now; `None` before it opens.
    pub customer_id: Option<Str>,
}

impl OwnedBy {
    /// Who owns the account after `event`.
    #[must_use]
    pub fn after(self, event: &AccountEvent) -> OwnedBy {
        match event {
            AccountEvent::AccountOpened { customer_id, .. }
            | AccountEvent::OwnerChanged { customer_id, .. } => {
                OwnedBy { customer_id: Some(customer_id.clone()) }
            }
            _ => self,
        }
    }
}
