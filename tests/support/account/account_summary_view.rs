use super::{Account, AccountEvent};
use alchemy_domain_test::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub balance: i64,
    pub movements: u32,
}

pub struct AccountSummary;

impl View for AccountSummary {
    const NAME: &'static str = "AccountSummary";
    type State = Summary;
}

impl Folds<Account> for AccountSummary {
    fn fold(mut state: Summary, _: &Ref<Account>, event: &AccountEvent) -> Summary {
        if let AccountEvent::MoneyDeposited { balance_after, .. }
        | AccountEvent::MoneyWithdrawn { balance_after, .. } = event
        {
            state.balance = *balance_after;
            state.movements += 1;
        }
        state
    }
}
