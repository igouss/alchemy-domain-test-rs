use super::{Customer, CustomerEvent};
use crate::CurrentActor;
use crate::account::{OpenAccount, OpenRejection};
use alchemy_domain_test::{Effects, Policy, Reacts, Str, Trigger};

/// The id of a customer's main account: `c-1-main`.
#[must_use]
pub fn main_account_id(customer_id: &str) -> Str {
    format!("{customer_id}-main").into()
}

/// Whenever a customer registers, open their main account, as the customer.
#[derive(Debug, Policy)]
#[policy(sources(Customer))]
pub struct MainAccountProvisioning;

impl Reacts<Customer> for MainAccountProvisioning {
    async fn react(&self, cx: Effects, trigger: Trigger<Customer>) {
        let CustomerEvent::CustomerRegistered { name, tax_id, .. } = trigger.event;
        let customer_id = trigger.source.id();
        let open = OpenAccount { account_id: main_account_id(customer_id), owner: name, tax_id };
        let as_customer = cx.with(CurrentActor::Customer(customer_id.into()));
        // AlreadyOpen means the account is there already. NotACustomer cannot
        // happen: it is sent as the customer.
        let (Ok(_) | Err(OpenRejection::AlreadyOpen | OpenRejection::NotACustomer)) =
            as_customer.send(open).await;
    }
}
