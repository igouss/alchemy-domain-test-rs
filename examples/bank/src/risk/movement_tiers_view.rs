use super::{LargeMovements, MovementEvent, Movements};
use alchemy_domain_test::prelude::*;

/// How many accounts made their first, second, ... large movement: a view
/// over `LargeMovements` keyed by that view's state, not by the account.
#[derive(Debug)]
pub struct MovementTiers;

impl View for MovementTiers {
    const NAME: &'static str = "MovementTiers";
    type State = u32;
    type Event = Never;
    type Context = ();
    type Rejection = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Emitted<LargeMovements>>();
    }
}

impl Folds<Emitted<LargeMovements>> for MovementTiers {
    fn keys(_: &Ref<Emitted<LargeMovements>>, _: &MovementEvent, state: &Movements) -> Vec<To> {
        vec![To::key(state.large.to_string())]
    }

    fn fold(accounts: u32, _: &Fold<'_, Emitted<LargeMovements>>) -> u32 {
        accounts + 1
    }
}
