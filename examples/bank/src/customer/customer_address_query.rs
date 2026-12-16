use super::ContactDetails;
use crate::{CurrentActor, Forbidden};
use alchemy_domain_test::query::{Answers, Ask, Query};
use alchemy_domain_test::{Aggregate, Exit, Message};

/// Which customer's address to read.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct OfCustomer {
    /// The customer whose address to open.
    pub customer_id: String,
}

/// A customer's address, opened: `None` when none was set, and once the
/// customer's key is shredded.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct AddressReply {
    /// The address in plain text; `None` when none was set, or the customer's key is shredded.
    pub address: Option<String>,
}

/// A customer's address, opened for the customer or an agent.
#[derive(Debug, Query)]
#[query(input = OfCustomer, output = AddressReply, context = CurrentActor, rejection = Forbidden)]
pub struct CustomerAddress;

/// Answers [`CustomerAddress`]: checks who is asking, then opens the sealed
/// address with the vault.
#[derive(Debug)]
pub struct AddressBook;

impl Answers<CustomerAddress> for AddressBook {
    fn answer(
        &self,
        input: &OfCustomer,
        ask: &Ask<'_, CurrentActor>,
    ) -> Exit<AddressReply, Forbidden> {
        if let CurrentActor::Customer(caller) = ask.context()
            && *caller != input.customer_id
        {
            return Exit::Failure(Forbidden { reason: "that is not your address".into() });
        }
        let contact = ask.world().state(&ContactDetails::at(&input.customer_id));
        Exit::Success(AddressReply {
            address: contact.address.and_then(|address| ask.open(&address)),
        })
    }
}
