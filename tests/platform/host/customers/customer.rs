//! Customers: registered under a name.

use alchemy_domain_test::{Aggregate, Block, Command, Cx, Envelope, Handles, Message};
use std::convert::Infallible;

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum CustomerEvent {
    Registered { name: String },
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(crate) struct CustomerState {
    pub name: String,
}

#[derive(Block)]
pub(crate) struct Customer;

impl Aggregate for Customer {
    type State = CustomerState;
    type Event = CustomerEvent;
    type Commands = Register;
    fn evolve(_: CustomerState, event: &CustomerEvent, _: &Envelope<'_>) -> CustomerState {
        let CustomerEvent::Registered { name } = event;
        CustomerState { name: name.clone() }
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct Register {
    pub id: String,
    pub name: String,
}

impl Handles<Register> for Customer {
    fn target(command: &Register) -> String {
        command.id.clone()
    }
    fn decide(
        _: &CustomerState,
        command: &Register,
        _: &Cx<'_>,
    ) -> Result<Vec<CustomerEvent>, Infallible> {
        Ok(vec![CustomerEvent::Registered { name: command.name.clone() }])
    }
    fn reply(_: &CustomerState, _: &Register) {}
}
