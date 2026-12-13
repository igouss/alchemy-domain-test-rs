use super::{Account, AccountEvent, NotOwner, must_own};
use crate::CurrentActor;
use alchemy_domain_test::read::{ReadRequest, Validates};
use alchemy_domain_test::{Fold, Folds, Int, Message, Str, View};

/// An account's owner, balance and status, and how many times its balance moved.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Summary {
    /// The customer who owns the account now; `None` before it opens.
    pub customer_id: Option<Str>,
    /// The holder's name given at opening; `None` before it opens.
    pub owner: Option<Str>,
    /// The balance after its latest movement, in cents.
    pub balance: Int,
    /// How many events moved its balance.
    pub movements: u32,
    /// Whether it was frozen: money no longer leaves it.
    pub frozen: bool,
    /// Whether it was closed.
    pub closed: bool,
}

/// The current balance and status of one account. It emits every event it
/// applies, each with the summary after it: what `AccountCards` and
/// `CustomerDashboard` read. Its owner and agents read it.
#[derive(Debug, View)]
#[view(
    state = Summary,
    event = AccountEvent,
    sources(Account),
    context = CurrentActor,
    rejection = NotOwner,
)]
pub struct AccountSummary;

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
impl Validates<AccountSummary> for AccountSummary {
    fn validate(
        &self,
        read: &ReadRequest<'_, CurrentActor>,
        summary: Option<&Summary>,
    ) -> Result<(), NotOwner> {
        must_own(read.context(), summary.and_then(|summary| summary.customer_id.as_ref()))
    }
}
