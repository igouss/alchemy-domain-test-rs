use super::{
    ClaimEvent, ClaimState, Customer, CustomerEvent, CustomerState, RegisterCustomer,
    RegistrationRejection, UsernameClaim,
};
use crate::CurrentActor;
use alchemy_domain_test::decision::{Decision, DecisionTransition, Slot};
use alchemy_domain_test::{Cx, rule};

/// Register a customer and claim their username together. Both are
/// recorded, or neither is: a taken username rejects the registration, and
/// two customers who ask for one name at the same moment can't both get it.
#[derive(Debug)]
pub struct Registration;

impl Decision for Registration {
    type Command = RegisterCustomer;
    type Reads = (Slot<Customer>, Slot<UsernameClaim>);

    fn reads(command: &RegisterCustomer) -> (String, String) {
        (command.customer_id.to_string(), command.username.to_string())
    }

    fn decide(
        (customer, claim): &mut Self::Reads,
        command: &RegisterCustomer,
        cx: &Cx<'_, CurrentActor>,
    ) -> Result<(), RegistrationRejection> {
        if let CurrentActor::Customer(caller) = cx.context()
            && caller.as_str() != customer.id()
        {
            return Err(RegistrationRejection::NotTheCustomer);
        }
        if *customer.state() != CustomerState::New {
            return Err(RegistrationRejection::AlreadyRegistered);
        }
        if *claim.state() != ClaimState::Free {
            return Err(RegistrationRejection::UsernameTaken);
        }
        customer.record(CustomerEvent::CustomerRegistered {
            name: command.name.clone(),
            username: command.username.clone(),
            tax_id: command.tax_id.clone(),
        });
        claim.record(ClaimEvent::UsernameClaimed { customer_id: customer.id().into() });
        Ok(())
    }

    fn reply(_: &Self::Reads, _: &RegisterCustomer) {}

    fn transitions() -> Vec<DecisionTransition<Self>> {
        vec![
            DecisionTransition::new(
                "TheNameGoesToWhoRegistered",
                rule!(|step| {
                    let (customer, claim) = step.after();
                    let command = step.command();
                    matches!(customer.state(), CustomerState::Registered { username, .. }
                    if *username == command.username)
                        && matches!(claim.state(), ClaimState::Claimed { customer_id }
                        if *customer_id == command.customer_id)
                }),
            ),
            DecisionTransition::new(
                "OnlyAFreeNameIsClaimed",
                rule!(|step| { *step.before().1.state() == ClaimState::Free }),
            ),
        ]
    }
}
