use crate::customer::{AddressBook, ContactDetails, CustomerAddress, ForgetCustomer};
use alchemy_domain_test::prelude::*;

/// The bank's customers' contact details: what is sealed under each
/// customer's key, the query that opens it, and the saga that forgets them.
///
/// # Panics
/// When its declaration has a problem (`build`'s `DefinitionError`). It
/// has none: every story of the people model builds it.
#[must_use]
pub fn people() -> Model {
    Model::builder("People")
        .aggregate(ContactDetails)
        .query(CustomerAddress, |_| AddressBook)
        .saga(ForgetCustomer, |_| ForgetCustomer)
        .build()
        .expect("the people model is well defined")
}
