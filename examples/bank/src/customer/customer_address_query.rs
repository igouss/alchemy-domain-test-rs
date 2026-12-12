use super::ContactDetails;
use crate::CurrentActor;
use alchemy_domain_test::prelude::*;

/// Which customer's address to read.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct OfCustomer {
    pub customer_id: Str,
}

/// A customer's address, opened: `None` when none was set, and once the
/// customer's key is shredded.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct AddressReply {
    pub address: Option<Str>,
}

/// The caller may not read what they asked for.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Forbidden {
    pub reason: Str,
}

/// A customer's address, opened for the customer or an agent.
#[derive(Debug)]
pub struct CustomerAddress;

impl Query for CustomerAddress {
    const NAME: &'static str = "CustomerAddress";
    type Input = OfCustomer;
    type Output = AddressReply;
    type Rejection = Forbidden;
    type Context = CurrentActor;
}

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
