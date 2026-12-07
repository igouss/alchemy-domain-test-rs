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

/// The current balance and status of one account. It emits every event it
/// applies, each with the summary after it: what `AccountCards` and
/// `CustomerDashboard` read.
#[derive(Debug)]
pub struct AccountSummary;

impl View for AccountSummary {
    const NAME: &'static str = "AccountSummary";
    type State = Summary;
    type Event = AccountEvent;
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
            AccountEvent::OwnerChanged { customer_id, .. } => {
                summary.customer_id = Some(customer_id.clone());
            }
            AccountEvent::AccountFrozen { .. } => summary.frozen = true,
            AccountEvent::AccountClosed => summary.closed = true,
            _ => {}
        }
        summary
    }

    fn emit(fold: &Fold<'_, Account>, _: &Summary, _: &Summary) -> Vec<AccountEvent> {
        let applied = fold.event.balance_after().is_some()
            || matches!(
                fold.event,
                AccountEvent::AccountOpened { .. }
                    | AccountEvent::OwnerChanged { .. }
                    | AccountEvent::AccountFrozen { .. }
                    | AccountEvent::AccountClosed
            );
        if applied { vec![fold.event.clone()] } else { Vec::new() }
    }
}
