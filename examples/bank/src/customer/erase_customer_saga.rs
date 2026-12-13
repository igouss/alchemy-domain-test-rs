use super::{
    Customer, CustomerDashboard, CustomerState, DeleteCustomer, ReleaseUsername, UsernameClaim,
};
use crate::account::{Account, ForgetOwner};
use alchemy_domain_test::aggregate::Ref;
use alchemy_domain_test::rewrite::Rewrite;
use alchemy_domain_test::saga::{Executes, Saga};
use alchemy_domain_test::{Aggregate, Effects};
use std::convert::Infallible;

/// Removes everything that identifies a customer: their name on each account
/// they own, their username's claim, and the customer. Each step returns
/// once every view, projection and stream built from what it rewrote has
/// caught up, so the run ends only once the name is gone everywhere. A
/// rewrite that would break a rule of what it rewrites ends the run died,
/// with what it would break.
///
/// No command of the bank starts it: the operator who handles the
/// customer's request does.
#[derive(Debug, Saga)]
pub struct EraseCustomer;

impl Executes<EraseCustomer> for EraseCustomer {
    async fn run(&self, cx: Effects, customer_id: String, (): ()) -> Result<(), Infallible> {
        // Read before anything is removed: the steps after this one need them.
        let accounts: Vec<String> = (cx.view(CustomerDashboard, &customer_id).await)
            .map(|dashboard| dashboard.balances.into_keys().collect())
            .unwrap_or_default();
        let customer = Customer::at(&customer_id);
        let username = match cx.state(&customer).await {
            CustomerState::Registered { username, .. } => Some(username),
            CustomerState::New => None,
        };
        // The key goes first: from here on, nothing sealed for the customer
        // opens, in the model or in any copy of its events.
        cx.shred(&customer_id).await;
        for account in accounts {
            let forget = ForgetOwner { customer_id: customer_id.as_str().into() };
            rewrite_or_die(&cx, &Account::at(account), forget).await;
        }
        if let Some(username) = username {
            rewrite_or_die(&cx, &UsernameClaim::at(username.as_str()), ReleaseUsername).await;
        }
        rewrite_or_die(&cx, &customer, DeleteCustomer).await;
        Ok(())
    }
}

async fn rewrite_or_die<R: Rewrite>(cx: &Effects, instance: &Ref<R::Aggregate>, rewrite: R) {
    if let Err(broken) = cx.rewrite(instance, rewrite).await {
        cx.defect::<()>(broken.to_string()).await;
    }
}
