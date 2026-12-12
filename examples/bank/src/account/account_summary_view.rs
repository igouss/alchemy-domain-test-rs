use super::{Account, AccountEvent, NotOwner, must_own};
use crate::CurrentActor;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::read::{ReadRequest, ValidatesView};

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
/// `CustomerDashboard` read. Its owner and agents read it.
#[derive(Debug)]
pub struct AccountSummary;

impl View for AccountSummary {
    const NAME: &'static str = "AccountSummary";
    type State = Summary;
    type Event = AccountEvent;
    type Context = CurrentActor;
    type Rejection = NotOwner;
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

/// Judged again on every read: an account reassigned refuses its old owner.
impl ValidatesView<AccountSummary> for AccountSummary {
    fn validate(
        &self,
        read: &ReadRequest<'_, CurrentActor>,
        summary: Option<&Summary>,
    ) -> Result<(), NotOwner> {
        must_own(read.context(), summary.and_then(|summary| summary.customer_id.as_ref()))
    }
}
