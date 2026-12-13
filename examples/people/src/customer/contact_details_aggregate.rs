use super::{Address, SetAddress};
use alchemy_domain_test::{Aggregate, Block, Envelope, Invariant, Message, rule};

/// How to reach a customer. Everything it records is sealed under the
/// customer's key, so shredding that key is all it takes to forget it.
#[derive(Debug, Block)]
pub struct ContactDetails;

/// What `ContactDetails` holds of a customer: their address, sealed, if they gave one.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Contact {
    /// The customer's address, sealed under their key; `None` until one is set.
    pub address: Option<Address>,
}

/// What happened to a customer's contact details.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum ContactEvent {
    /// The customer's address was set, replacing any before it.
    AddressSet {
        /// The address, sealed under the customer's key.
        address: Address,
    },
}

impl Aggregate for ContactDetails {
    type State = Contact;
    type Event = ContactEvent;
    type Commands = SetAddress;

    fn evolve(_: Contact, event: &ContactEvent, _: &Envelope<'_>) -> Contact {
        match event {
            ContactEvent::AddressSet { address } => Contact { address: Some(address.clone()) },
        }
    }

    fn invariants() -> Vec<Invariant<Contact>> {
        vec![Invariant::new(
            "NothingIsStoredPlain",
            rule!(|contact: &Contact| {
                contact.address.as_ref().is_none_or(|address| !address.is_plain())
            }),
        )]
    }
}
