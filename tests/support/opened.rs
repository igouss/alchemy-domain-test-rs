//! An account of the example bank, as a test opens it.

use alchemy_domain_test::Redacted;
use bank_domain::AccountEvent;

/// The account a customer opened in their own name: their id is their name, their tax id
/// `tax-<name>`.
pub(crate) fn opened_by(owner: &str) -> AccountEvent {
    AccountEvent::AccountOpened {
        customer_id: owner.into(),
        owner: owner.into(),
        tax_id: Redacted::new(format!("tax-{owner}").into()),
    }
}
