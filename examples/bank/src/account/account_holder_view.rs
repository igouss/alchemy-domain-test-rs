use super::{Account, AccountEvent, AccountState};
use alchemy_domain_test::{Fold, Folds, Message, View};

/// Who holds an account and what it holds.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Holder {
    /// The holder's name from the opening, or from a roll-up of an open account; `None` before
    /// either, or after a roll-up of one not open.
    pub owner: Option<String>,
    /// The balance after the last movement or roll-up folded, in cents.
    pub balance: i64,
    /// How many of the account's events the key folded.
    pub folded: u32,
}

/// Each account's holder and balance, as of every event it folded, a
/// roll-up included.
#[derive(Debug, View)]
#[view(state = Holder, sources(Account))]
pub struct AccountHolder;

impl Folds<Account> for AccountHolder {
    fn fold(mut holder: Holder, fold: &Fold<'_, Account>) -> Holder {
        if let Some(balance) = fold.event.balance_after() {
            holder.balance = balance;
        }
        match fold.event {
            AccountEvent::AccountOpened { owner, .. } => holder.owner = Some(owner.clone()),
            AccountEvent::BalanceBroughtForward { account } => {
                holder.owner = match account {
                    AccountState::Open(open) => Some(open.owner.clone()),
                    AccountState::Unopened | AccountState::Closed => None,
                };
                holder.balance = account.balance();
            }
            _ => {}
        }
        holder.folded += 1;
        holder
    }
}
