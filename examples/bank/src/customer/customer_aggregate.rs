use alchemy_domain_test::{Aggregate, Block, Envelope, Message, Redacted};

/// Whether a customer has registered, and under what name and username.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub enum CustomerState {
    /// Not registered yet: the state of every customer id at first.
    #[default]
    New,
    /// Registered, by `Registration`.
    Registered {
        /// The customer's name, as they registered it.
        name: String,
        /// The username they claimed as they registered.
        username: String,
    },
}

/// What happened to a customer.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum CustomerEvent {
    /// The customer signed up: `Registration` records it with the username's claim.
    CustomerRegistered {
        /// The customer's name, as they gave it.
        name: String,
        /// The username they claimed.
        username: String,
        /// Their tax id, never printed in a report.
        tax_id: Redacted<String>,
    },
}

/// A customer. It decides nothing alone: registering involves the username
/// too, so `Registration` decides it and records `CustomerRegistered` here.
#[derive(Debug, Block)]
pub struct Customer;

impl Aggregate for Customer {
    type State = CustomerState;
    type Event = CustomerEvent;
    type Commands = ();

    fn evolve(_: CustomerState, event: &CustomerEvent, _: &Envelope<'_>) -> CustomerState {
        let CustomerEvent::CustomerRegistered { name, username, .. } = event;
        CustomerState::Registered { name: name.clone(), username: username.clone() }
    }
}
