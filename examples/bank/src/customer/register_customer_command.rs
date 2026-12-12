use crate::CurrentActor;
use alchemy_domain_test::prelude::*;

/// Sign up as a customer under a unique username. It involves the customer
/// and the username, so `Registration` decides it across both;
/// `MainAccountProvisioning` then opens the customer's main account, under
/// the tax id given here.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct RegisterCustomer {
    pub customer_id: Str,
    pub name: Str,
    pub username: Str,
    /// Never printed in a report.
    pub tax_id: Redacted<Str>,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum RegistrationRejection {
    AlreadyRegistered,
    /// A customer may only register themselves.
    NotTheCustomer,
    /// Someone else holds this username.
    UsernameTaken,
}

impl Command for RegisterCustomer {
    const NAME: &'static str = "RegisterCustomer";
    type Rejection = RegistrationRejection;
    type Reply = ();
    type Context = CurrentActor;
}
