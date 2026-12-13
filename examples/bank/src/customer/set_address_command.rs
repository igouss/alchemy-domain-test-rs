use super::{Address, Contact, ContactDetails, ContactEvent};
use crate::CurrentActor;
use alchemy_domain_test::{Command, Cx, Handles, Message, Str, Symbolic};

/// Tell the bank where a customer lives: the address is sealed as the
/// command arrives, as every value a command carries to be sealed is.
#[derive(Clone, Debug, PartialEq, Message, Command, Symbolic)]
#[command(context = CurrentActor, rejection = NotYourAddress)]
pub struct SetAddress {
    /// The customer whose address it is: a customer may only set their own.
    pub customer_id: Str,
    /// The address, sealed under that customer's key.
    pub address: Address,
}

/// A customer may only set their own address, sealed under their own key.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct NotYourAddress;

impl Handles<SetAddress> for ContactDetails {
    fn target(command: &SetAddress) -> String {
        command.customer_id.to_string()
    }
    fn decide(
        _: &Contact,
        command: &SetAddress,
        cx: &Cx<'_, CurrentActor>,
    ) -> Result<Vec<ContactEvent>, NotYourAddress> {
        if let CurrentActor::Customer(caller) = cx.context()
            && *caller != command.customer_id
        {
            return Err(NotYourAddress);
        }
        // The subject names whose key seals the value: it must be this customer's.
        if command.customer_id != *command.address.subject() {
            return Err(NotYourAddress);
        }
        Ok(vec![ContactEvent::AddressSet { address: command.address.clone() }])
    }
    fn reply(_: &Contact, _: &SetAddress) {}
}
