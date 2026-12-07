use super::{Account, AccountEvent};
use alchemy_domain_test::prelude::*;

/// An account's owner, balance and status, and how many times its balance moved.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Summary {
    pub customer_id: Option<Str>,
    pub owner: Option<Str>,
    pub balance: Int,
    pub movements: u32,
    pub frozen: bool,
    pub closed: bool,
}

#[derive(Debug)]
pub struct AccountSummary;

impl View for AccountSummary {
    const NAME: &'static str = "AccountSummary";
    type State = Summary;
    type Event = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Account>();
    }
}

impl Folds<Account> for AccountSummary {
    fn fold(mut summary: Summary, fold: &Fold<'_, Account>) -> Summary {
        if let Some(balance) = fold.event.balance_after() {
            summary.balance = balance;
            summary.movements += 1;
        }
        match fold.event {
            AccountEvent::AccountOpened { customer_id, owner, .. } => {
                summary.customer_id = Some(customer_id.clone());
                summary.owner = Some(owner.clone());
            }
            AccountEvent::AccountFrozen { .. } => summary.frozen = true,
            AccountEvent::AccountClosed => summary.closed = true,
            _ => {}
        }
        summary
    }
}
