//! Customers: registered under a name.

use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum CustomerEvent {
    Registered { name: String },
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct CustomerState {
    pub name: String,
}

pub struct Customer;

impl Aggregate for Customer {
    const NAME: &'static str = "Customer";
    type State = CustomerState;
    type Event = CustomerEvent;
    type Commands = Register;
    fn evolve(_: CustomerState, event: &CustomerEvent, _: &Envelope<'_>) -> CustomerState {
        let CustomerEvent::Registered { name } = event;
        CustomerState { name: name.clone() }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Register {
    pub id: String,
    pub name: String,
}

impl Command for Register {
    const NAME: &'static str = "Register";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}

impl Handles<Register> for Customer {
    fn target(command: &Register) -> String {
        command.id.clone()
    }
    fn decide(
        _: &CustomerState,
        command: &Register,
        _: &Cx<'_>,
    ) -> Result<Vec<CustomerEvent>, Never> {
        Ok(vec![CustomerEvent::Registered { name: command.name.clone() }])
    }
    fn reply(_: &CustomerState, _: &Register) {}
}
