use super::{Account, AccountEvent};
use alchemy_domain_test::prelude::*;

/// Who holds an account and what it holds, as the holder's card shows it.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Holder {
    pub owner: Option<Str>,
    pub balance: Int,
    /// How many of the account's events the key folded.
    pub folded: u32,
}

/// What `AccountHolder` emits for each movement, with the holder after it.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum HolderEvent {
    BalanceMoved { balance: Int },
}

/// Each account's holder and balance, emitting every movement: what the
/// `HolderCards` projection reads, with the holder as it stands.
#[derive(Debug)]
pub struct AccountHolder;

impl View for AccountHolder {
    const NAME: &'static str = "AccountHolder";
    type State = Holder;
    type Event = HolderEvent;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Account>();
    }
}

impl Folds<Account> for AccountHolder {
    fn fold(mut holder: Holder, fold: &Fold<'_, Account>) -> Holder {
        match fold.event {
            AccountEvent::AccountOpened { owner, .. } => holder.owner = Some(owner.clone()),
            AccountEvent::MoneyDeposited { balance_after, .. }
            | AccountEvent::MoneyWithdrawn { balance_after, .. } => holder.balance = *balance_after,
            AccountEvent::BalanceBroughtForward { owner, balance, .. } => {
                holder.owner.clone_from(owner);
                holder.balance = *balance;
            }
            AccountEvent::AccountFlagged { .. } => {}
        }
        holder.folded += 1;
        holder
    }

    fn emit(fold: &Fold<'_, Account>, _: &Holder, after: &Holder) -> Vec<HolderEvent> {
        match fold.event {
            AccountEvent::MoneyDeposited { .. } | AccountEvent::MoneyWithdrawn { .. } => {
                vec![HolderEvent::BalanceMoved {
                    balance: after.balance,
                }]
            }
            _ => Vec::new(),
        }
    }
}
