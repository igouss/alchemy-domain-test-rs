use alchemy_domain_test::*;

#[derive(Clone, Debug, PartialEq)]
pub enum AccountEvent {
    AccountOpened { owner: String },
    MoneyDeposited { amount: i64, balance_after: i64 },
    MoneyWithdrawn { amount: i64, balance_after: i64 },
    AccountFlagged { risk: u8 },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccountState {
    pub owner: Option<String>,
    pub balance: i64,
    pub flagged: bool,
}

pub struct Account;

impl Aggregate for Account {
    const NAME: &'static str = "Account";
    type State = AccountState;
    type Event = AccountEvent;

    fn evolve(mut state: AccountState, event: &AccountEvent) -> AccountState {
        match event {
            AccountEvent::AccountOpened { owner } => state.owner = Some(owner.clone()),
            AccountEvent::MoneyDeposited { balance_after, .. }
            | AccountEvent::MoneyWithdrawn { balance_after, .. } => state.balance = *balance_after,
            AccountEvent::AccountFlagged { .. } => state.flagged = true,
        }
        state
    }

    fn invariants() -> Vec<Invariant<AccountState>> {
        vec![Invariant::new("NeverOverdrawn", |account| {
            account.balance >= 0
        })]
    }

    fn transitions() -> Vec<Transition<AccountState>> {
        vec![Transition::new(
            "AFlaggedAccountStaysFlagged",
            |before, after| !before.flagged || after.flagged,
        )]
    }
}
