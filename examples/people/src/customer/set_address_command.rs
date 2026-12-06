use super::{Address, Contact, ContactDetails, ContactEvent};
use crate::CurrentActor;
use alchemy_domain_test::prelude::*;

/// Tell the bank where a customer lives: the address is sealed as the
/// command arrives, as every value a command carries to be sealed is.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct SetAddress {
    pub customer_id: Str,
    pub address: Address,
}

/// A customer may only set their own address, sealed under their own key.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct NotYourAddress;

impl Command for SetAddress {
    const NAME: &'static str = "SetAddress";
    type Rejection = NotYourAddress;
    type Reply = ();
}

impl Handles<SetAddress> for ContactDetails {
    fn target(command: &SetAddress) -> String {
        command.customer_id.to_string()
    }
    fn decide(
        _: &Contact,
        command: &SetAddress,
        cx: &Cx<'_>,
    ) -> Result<Vec<ContactEvent>, NotYourAddress> {
        if let Some(CurrentActor::Customer(caller)) = cx.get::<CurrentActor>()
            && *caller != command.customer_id
        {
            return Err(NotYourAddress);
        }
        // The subject names whose key seals the value: it must be this customer's.
        if command.customer_id != command.address.subject() {
            return Err(NotYourAddress);
        }
        Ok(vec![ContactEvent::AddressSet {
            address: command.address.clone(),
        }])
    }
    fn reply(_: &Contact, _: &SetAddress) {}
}
