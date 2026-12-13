use crate::Cents;
use crate::account::{Account, AccountEvent};
use alchemy_domain_test::{Fold, Folds, Int, Message, View};

/// A movement of money worth a second look, as `LargeMovements` emits it.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum MovementEvent {
    /// A deposit or withdrawal of at least `LARGE`.
    LargeMovement {
        /// How much moved, in cents.
        amount: Cents,
    },
}

/// What `LargeMovements` keeps of an account.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Movements {
    /// How many large deposits and withdrawals the account made.
    pub large: u32,
}

/// The least a deposit or withdrawal moves to count as large, in cents.
pub const LARGE: Int = Int::new(1000);

/// Counts each account's large deposits and withdrawals, and emits each one.
#[derive(Debug, View)]
#[view(state = Movements, event = MovementEvent, sources(Account))]
pub struct LargeMovements;

fn large(event: &AccountEvent) -> Option<Cents> {
    match event {
        AccountEvent::MoneyDeposited { amount, .. }
        | AccountEvent::MoneyWithdrawn { amount, .. }
            if *amount >= LARGE =>
        {
            Some(*amount)
        }
        _ => None,
    }
}

impl Folds<Account> for LargeMovements {
    fn fold(mut state: Movements, fold: &Fold<'_, Account>) -> Movements {
        if large(fold.event).is_some() {
            state.large += 1;
        }
        state
    }

    fn emit(fold: &Fold<'_, Account>, _: &Movements, _: &Movements) -> Vec<MovementEvent> {
        large(fold.event)
            .map(|amount| MovementEvent::LargeMovement { amount })
            .into_iter()
            .collect()
    }
}
