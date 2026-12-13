use super::{Customer, CustomerEvent};
use crate::account::{AccountEvent, AccountSummary, Summary};
use crate::{CurrentActor, Forbidden};
use alchemy_domain_test::aggregate::Ref;
use alchemy_domain_test::read::{ReadRequest, Validates};
use alchemy_domain_test::view::{Emitted, To};
use alchemy_domain_test::{Fold, Folds, Int, Message, Str, View};
use std::collections::BTreeMap;

/// A customer's name, and the balance of each account they own, by its id.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Dashboard {
    /// The customer's name; `None` until they register.
    pub name: Option<Str>,
    /// The balance of each open account the customer owns, in cents, by account id.
    pub balances: BTreeMap<String, Int>,
}

impl Dashboard {
    /// What the customer's accounts hold together.
    #[must_use]
    pub fn total_balance(&self) -> Int {
        self.balances.values().copied().sum()
    }
}

/// A customer's accounts and balances, built from `AccountSummary`'s events
/// and the summary after each. An ownership change moves the account between
/// dashboards. The customer and agents read it.
#[derive(Debug, View)]
#[view(
    state = Dashboard,
    sources(Customer, Emitted<AccountSummary>),
    context = CurrentActor,
    rejection = Forbidden,
)]
pub struct CustomerDashboard;

impl Folds<Customer> for CustomerDashboard {
    fn fold(dashboard: Dashboard, fold: &Fold<'_, Customer>) -> Dashboard {
        let CustomerEvent::CustomerRegistered { name, .. } = fold.event;
        Dashboard { name: Some(name.clone()), ..dashboard }
    }
}

impl Folds<Emitted<AccountSummary>> for CustomerDashboard {
    fn keys(_: &Ref<Emitted<AccountSummary>>, event: &AccountEvent, summary: &Summary) -> Vec<To> {
        match event {
            AccountEvent::OwnerChanged { previous, customer_id, .. } => {
                vec![To::route("previous", previous), To::route("current", customer_id)]
            }
            _ => summary.customer_id.iter().map(To::key).collect(),
        }
    }

    fn fold(mut dashboard: Dashboard, fold: &Fold<'_, Emitted<AccountSummary>>) -> Dashboard {
        let account = fold.source.id().to_string();
        match fold.route {
            Some("previous") => {
                dashboard.balances.remove(&account);
            }
            _ if fold.state.closed => {
                dashboard.balances.remove(&account);
            }
            _ => {
                dashboard.balances.insert(account, fold.state.balance);
            }
        }
        dashboard
    }
}

/// Keyed by customer, so the key alone decides who reads it.
impl Validates<CustomerDashboard> for CustomerDashboard {
    fn validate(
        &self,
        read: &ReadRequest<'_, CurrentActor>,
        _: Option<&Dashboard>,
    ) -> Result<(), Forbidden> {
        match read.context() {
            CurrentActor::Agent(_) => Ok(()),
            CurrentActor::Customer(customer) if *customer == read.key() => Ok(()),
            _ => Err(Forbidden { reason: "that is not your dashboard".into() }),
        }
    }
}
