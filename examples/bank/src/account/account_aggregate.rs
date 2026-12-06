use super::{DepositMoney, FlagAccount, OpenAccount, WithdrawMoney};
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum AccountEvent {
    AccountOpened {
        owner: Str,
        tax_id: Redacted<Str>,
    },
    MoneyDeposited {
        amount: Int,
        balance_after: Int,
    },
    MoneyWithdrawn {
        amount: Int,
        balance_after: Int,
    },
    AccountFlagged {
        risk: Int,
    },
    /// The roll-up of an account's history (`BringForward`): its whole state.
    BalanceBroughtForward {
        owner: Option<Str>,
        balance: Int,
        flagged: bool,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Message, Symbolic)]
pub struct AccountState {
    pub owner: Option<Str>,
    pub balance: Int,
    pub flagged: bool,
}

#[derive(Debug)]
pub struct Account;

impl Aggregate for Account {
    const NAME: &'static str = "Account";
    type State = AccountState;
    type Event = AccountEvent;
    type Commands = (OpenAccount, DepositMoney, WithdrawMoney, FlagAccount);

    fn evolve(mut state: AccountState, event: &AccountEvent, _: &Envelope<'_>) -> AccountState {
        match event {
            AccountEvent::AccountOpened { owner, .. } => state.owner = Some(owner.clone()),
            AccountEvent::MoneyDeposited { balance_after, .. }
            | AccountEvent::MoneyWithdrawn { balance_after, .. } => state.balance = *balance_after,
            AccountEvent::AccountFlagged { .. } => state.flagged = true,
            AccountEvent::BalanceBroughtForward {
                owner,
                balance,
                flagged,
            } => {
                state = AccountState {
                    owner: owner.clone(),
                    balance: *balance,
                    flagged: *flagged,
                };
            }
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
