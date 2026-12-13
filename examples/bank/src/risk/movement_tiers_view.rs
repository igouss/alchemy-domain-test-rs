use super::{LargeMovements, MovementEvent, Movements};
use alchemy_domain_test::aggregate::Ref;
use alchemy_domain_test::view::{Emitted, To};
use alchemy_domain_test::{Fold, Folds, View};

/// How many accounts made their first, second, ... large movement: a view
/// over `LargeMovements` keyed by that view's state, not by the account.
#[derive(Debug, View)]
#[view(state = u32, sources(Emitted<LargeMovements>))]
pub struct MovementTiers;

impl Folds<Emitted<LargeMovements>> for MovementTiers {
    fn keys(_: &Ref<Emitted<LargeMovements>>, _: &MovementEvent, state: &Movements) -> Vec<To> {
        vec![To::key(state.large.to_string())]
    }

    fn fold(accounts: u32, _: &Fold<'_, Emitted<LargeMovements>>) -> u32 {
        accounts + 1
    }
}
