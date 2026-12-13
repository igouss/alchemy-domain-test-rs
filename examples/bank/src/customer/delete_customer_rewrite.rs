use super::Customer;
use alchemy_domain_test::rewrite::Rewrite;
use alchemy_domain_test::{Block, Message};

/// Removes a customer: every event, and with them the name and the username.
#[derive(Clone, Debug, PartialEq, Message, Block)]
pub struct DeleteCustomer;

impl Rewrite for DeleteCustomer {
    type Aggregate = Customer;
    const DELETES: bool = true;
}
