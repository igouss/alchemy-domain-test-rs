use super::Customer;
use alchemy_domain_test::prelude::*;

/// Removes a customer: every event, and with them the name and the username.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct DeleteCustomer;

impl Rewrite for DeleteCustomer {
    const NAME: &'static str = "DeleteCustomer";
    type Aggregate = Customer;
    const DELETES: bool = true;
}
