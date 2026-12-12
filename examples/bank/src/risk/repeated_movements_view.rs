use super::{LargeMovements, Movements};
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum RepeatEvent {
    RepeatedLargeMovements { count: u32 },
}

/// A view over a view, with no state of its own: from the second large
/// movement of an account on, it emits how many there were, read from
/// `LargeMovements`' state.
#[derive(Debug, View)]
#[view(event = RepeatEvent, sources(Emitted<LargeMovements>))]
pub struct RepeatedMovements;

impl Folds<Emitted<LargeMovements>> for RepeatedMovements {
    fn emit(fold: &Fold<'_, Emitted<LargeMovements>>, (): &(), (): &()) -> Vec<RepeatEvent> {
        let Movements { large } = fold.state;
        if *large >= 2 {
            vec![RepeatEvent::RepeatedLargeMovements { count: *large }]
        } else {
            vec![]
        }
    }
}
