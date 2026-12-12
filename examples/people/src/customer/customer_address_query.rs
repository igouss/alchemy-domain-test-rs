use super::ContactDetails;
use alchemy_domain_test::prelude::*;

/// Which customer's address to read.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct OfCustomer {
    pub customer_id: Str,
}

/// A customer's address, opened where it is served: `None` when none was
/// set, and once the customer's key is shredded.
#[derive(Debug)]
pub struct CustomerAddress;

impl Query for CustomerAddress {
    const NAME: &'static str = "CustomerAddress";
    type Input = OfCustomer;
    type Output = Option<Str>;
    type Rejection = Never;
    type Context = ();
}

/// Answers [`CustomerAddress`] from the customer's contact details.
#[derive(Debug)]
pub struct AddressBook;

impl Answers<CustomerAddress> for AddressBook {
    fn answer(&self, input: &OfCustomer, ask: &Ask<'_>) -> Exit<Option<Str>, Never> {
        let contact = ask.world().state(&ContactDetails::at(&input.customer_id));
        Exit::Success(contact.address.and_then(|address| ask.open(&address)))
    }
}
