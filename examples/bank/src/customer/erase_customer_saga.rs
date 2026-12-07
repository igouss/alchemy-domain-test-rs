use super::{
    Customer, CustomerDashboard, CustomerState, DeleteCustomer, ReleaseUsername, UsernameClaim,
};
use crate::account::{Account, ForgetOwner};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::rewrite::InvariantBroken;

/// A rewrite of the erasure would have broken a rule of what it rewrote, so
/// it stopped there (upstream dies).
#[derive(Clone, Debug, PartialEq, Message)]
pub struct ErasureRefused {
    pub rewrite: Str,
    pub invariant: Str,
}

impl From<InvariantBroken> for ErasureRefused {
    fn from(broken: InvariantBroken) -> ErasureRefused {
        ErasureRefused { rewrite: broken.rewrite.into(), invariant: broken.invariant.into() }
    }
}

/// Removes everything that identifies a customer: their name on each account
/// they own, their username's claim, and the customer. Each step returns
/// once every view, projection and stream built from what it rewrote has
/// caught up, so the run ends only once the name is gone everywhere.
///
/// No command of the bank starts it: the operator who handles the
/// customer's request does.
#[derive(Debug)]
pub struct EraseCustomer;

impl Saga for EraseCustomer {
    const NAME: &'static str = "EraseCustomer";
    type Input = ();
    type Output = ();
    type Rejection = ErasureRefused;
}

impl Executes<EraseCustomer> for EraseCustomer {
    async fn run(&self, cx: Effects, customer_id: String, (): ()) -> Result<(), ErasureRefused> {
        // Read before anything is removed: the steps after this one need them.
        let accounts: Vec<String> = (cx.view(CustomerDashboard, &customer_id))
            .map(|dashboard| dashboard.balances.into_keys().collect())
            .unwrap_or_default();
        let customer = Customer::at(&customer_id);
        let username = match cx.state(&customer) {
            CustomerState::Registered { username, .. } => Some(username),
            CustomerState::New => None,
        };
        // The key goes first: from here on, nothing sealed for the customer
        // opens, in the model or in any copy of its events.
        cx.shred(&customer_id).await;
        for account in accounts {
            let forget = ForgetOwner { customer_id: customer_id.as_str().into() };
            cx.rewrite(&Account::at(account), forget).await?;
        }
        if let Some(username) = username {
            cx.rewrite(&UsernameClaim::at(username.as_str()), ReleaseUsername).await?;
        }
        cx.rewrite(&customer, DeleteCustomer).await?;
        Ok(())
    }
}
