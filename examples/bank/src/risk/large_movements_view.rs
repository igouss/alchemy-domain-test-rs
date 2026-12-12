use crate::Cents;
use crate::account::{Account, AccountEvent};
use alchemy_domain_test::prelude::*;

/// A movement of money worth a second look, as `LargeMovements` emits it.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum MovementEvent {
    LargeMovement { amount: Cents },
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Movements {
    pub large: u32,
}

pub const LARGE: Int = Int::new(1000);

/// Counts each account's large deposits and withdrawals, and emits each one.
#[derive(Debug)]
pub struct LargeMovements;

impl View for LargeMovements {
    const NAME: &'static str = "LargeMovements";
    type State = Movements;
    type Event = MovementEvent;
    type Context = ();
    type Rejection = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Account>();
    }
}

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
