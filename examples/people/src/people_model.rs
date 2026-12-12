use crate::customer::{AddressBook, ContactDetails, CustomerAddress, ForgetCustomer};
use alchemy_domain_test::model::DefinitionError;
use alchemy_domain_test::prelude::*;

/// The bank's customers' contact details: what is sealed under each
/// customer's key, the query that opens it, and the saga that forgets them.
///
/// # Errors
/// When its declaration has a problem: a [`DefinitionError`]. It has
/// none: every story of the people model builds it.
pub fn people() -> Result<Model, DefinitionError> {
    Model::builder("People")
        .aggregate(ContactDetails)
        .query(CustomerAddress, |_| AddressBook)
        .saga(ForgetCustomer, |_| ForgetCustomer)
        .build()
}
