use super::{SendStatement, StatementEvent, StatementMailing};
use alchemy_domain_test::effects::Due;
use alchemy_domain_test::prelude::*;
use std::time::Duration;

/// The id a statement's delivery is scheduled under, on its instance.
pub const DELIVERY: &str = "delivery";

/// Whenever a statement is asked for, send it the next day (a scheduled
/// command); whenever the request is cancelled, unschedule it.
#[derive(Debug, Policy)]
#[policy(sources(StatementMailing))]
pub struct StatementDelivery;

impl Reacts<StatementMailing> for StatementDelivery {
    fn reacts_to(event: &StatementEvent) -> bool {
        matches!(event, StatementEvent::StatementRequested | StatementEvent::StatementCancelled)
    }

    async fn react(&self, cx: Effects, trigger: Trigger<StatementMailing>) {
        match trigger.event {
            StatementEvent::StatementRequested => {
                let send = SendStatement { account_id: trigger.source.id().into() };
                let due = Due::after(Duration::from_hours(24)).id(DELIVERY);
                cx.schedule(send, due).await;
            }
            StatementEvent::StatementCancelled => {
                // Already sent, or never scheduled: nothing left to cancel.
                let _ = cx.unschedule(&trigger.source, DELIVERY);
            }
            StatementEvent::StatementSent => {}
        }
    }
}
