use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub enum CustomerState {
    #[default]
    New,
    Registered {
        name: Str,
        username: Str,
    },
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum CustomerEvent {
    CustomerRegistered { name: Str, username: Str, tax_id: Redacted<Str> },
}

/// A customer. It decides nothing alone: registering involves the username
/// too, so `Registration` decides it and records `CustomerRegistered` here.
#[derive(Debug)]
pub struct Customer;

impl Aggregate for Customer {
    const NAME: &'static str = "Customer";
    type State = CustomerState;
    type Event = CustomerEvent;
    type Commands = ();

    fn evolve(_: CustomerState, event: &CustomerEvent, _: &Envelope<'_>) -> CustomerState {
        let CustomerEvent::CustomerRegistered { name, username, .. } = event;
        CustomerState::Registered { name: name.clone(), username: username.clone() }
    }
}
