use super::{Account, AccountEvent};
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Summary {
    pub balance: Int,
    pub movements: u32,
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
    fn fold(mut state: Summary, fold: &Fold<'_, Account>) -> Summary {
        if let AccountEvent::MoneyDeposited { balance_after, .. }
        | AccountEvent::MoneyWithdrawn { balance_after, .. } = fold.event
        {
            state.balance = *balance_after;
            state.movements += 1;
        }
        state
    }
}
