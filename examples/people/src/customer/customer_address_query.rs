use super::ContactDetails;
use alchemy_domain_test::query::{Answers, Ask, Query};
use alchemy_domain_test::{Aggregate, Exit, Message, Str};
use std::convert::Infallible;

/// Which customer's address to read.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct OfCustomer {
    /// The customer whose address to open.
    pub customer_id: Str,
}

/// A customer's address, opened where it is served: `None` when none was
/// set, and once the customer's key is shredded.
#[derive(Debug, Query)]
#[query(input = OfCustomer, output = Option<Str>)]
pub struct CustomerAddress;

/// Answers [`CustomerAddress`] from the customer's contact details.
#[derive(Debug)]
pub struct AddressBook;

impl Answers<CustomerAddress> for AddressBook {
    fn answer(&self, input: &OfCustomer, ask: &Ask<'_>) -> Exit<Option<Str>, Infallible> {
        let contact = ask.world().state(&ContactDetails::at(&input.customer_id));
        Exit::Success(contact.address.and_then(|address| ask.open(&address)))
    }
}
