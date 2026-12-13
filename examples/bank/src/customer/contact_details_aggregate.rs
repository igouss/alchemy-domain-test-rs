use super::{Address, SetAddress};
use alchemy_domain_test::aggregate::Transition;
use alchemy_domain_test::{Aggregate, Block, Envelope, Message, Symbolic, rule};

/// How to reach a customer. Everything it records is sealed under the
/// customer's key, so shredding that key is all it takes to forget it.
#[derive(Debug, Block)]
pub struct ContactDetails;

/// What `ContactDetails` holds of a customer: their address, sealed, if they gave one.
#[derive(Clone, Debug, Default, PartialEq, Message, Symbolic)]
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
        let ContactEvent::AddressSet { address } = event;
        Contact { address: Some(address.clone()) }
    }

    fn transitions() -> Vec<Transition<Self>> {
        // Upstream: cloudflare-domain ContactDetails.aggregate.ts `AnAddressIsSealedForItsCustomer`
        vec![Transition::new(
            "AnAddressIsSealedForItsCustomer",
            rule!(|step| {
                match (&step.after().address, step.command::<SetAddress>()) {
                    (Some(address), Some(set)) => set.customer_id == *address.subject(),
                    _ => true,
                }
            }),
        )]
    }
}
