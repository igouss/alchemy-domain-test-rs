use crate::CurrentActor;
use alchemy_domain_test::{Command, Message, Redacted, Str};

/// Sign up as a customer under a unique username. It involves the customer
/// and the username, so `Registration` decides it across both;
/// `MainAccountProvisioning` then opens the customer's main account, under
/// the tax id given here.
#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(context = CurrentActor, rejection = RegistrationRejection)]
pub struct RegisterCustomer {
    /// The customer to register: a customer may only register themselves.
    pub customer_id: Str,
    /// The customer's full name, as their dashboard shows it.
    pub name: Str,
    /// The username to claim: it must be free.
    pub username: Str,
    /// Never printed in a report.
    pub tax_id: Redacted<Str>,
}

/// Why a registration was refused.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum RegistrationRejection {
    /// The customer has registered already.
    AlreadyRegistered,
    /// A customer may only register themselves.
    NotTheCustomer,
    /// Someone else holds this username.
    UsernameTaken,
}
