use super::{LargeMovements, MovementEvent};
use crate::account::FlagAccount;
use alchemy_domain_test::prelude::*;

/// Whenever an account makes its third large movement, flag it: a policy on
/// a view's emitted events, reading the view's state from the trigger.
#[derive(Debug, Default)]
pub struct MovementReview;

pub const REVIEW_AT: u32 = 3;

impl Policy for MovementReview {
    const NAME: &'static str = "MovementReview";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Emitted<LargeMovements>>();
    }
}

impl Reacts<Emitted<LargeMovements>> for MovementReview {
    fn reacts_to(event: &MovementEvent) -> bool {
        matches!(event, MovementEvent::LargeMovement { .. })
    }

    async fn react(&self, cx: Effects, trigger: Trigger<Emitted<LargeMovements>>) {
        if trigger.state.large == REVIEW_AT {
            let _ = cx
                .send(FlagAccount {
                    account_id: trigger.source.id().into(),
                    risk: 60.into(),
                })
                .await;
        }
    }
}
