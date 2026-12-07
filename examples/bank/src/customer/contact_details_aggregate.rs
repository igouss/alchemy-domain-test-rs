use super::{Address, SetAddress};
use alchemy_domain_test::prelude::*;

/// How to reach a customer. Everything it records is sealed under the
/// customer's key, so shredding that key is all it takes to forget it.
#[derive(Debug)]
pub struct ContactDetails;

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Contact {
    pub address: Option<Address>,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum ContactEvent {
    AddressSet { address: Address },
}

impl Aggregate for ContactDetails {
    const NAME: &'static str = "ContactDetails";
    type State = Contact;
    type Event = ContactEvent;
    type Commands = SetAddress;

    fn evolve(_: Contact, event: &ContactEvent, _: &Envelope<'_>) -> Contact {
        let ContactEvent::AddressSet { address } = event;
        Contact { address: Some(address.clone()) }
    }
}
