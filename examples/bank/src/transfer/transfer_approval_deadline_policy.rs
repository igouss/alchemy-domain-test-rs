use super::{ExpireTransfer, Transfer, TransferEvent};
use alchemy_domain_test::effects::Due;
use alchemy_domain_test::{Effects, Policy, Reacts, Trigger};
use std::time::Duration;

/// How long the bank has to approve a large transfer.
pub const APPROVAL_WINDOW: Duration = Duration::from_hours(24);

/// Whenever a transfer needs approval, expire it if nobody approves it in
/// time. The Transfer decides the race: approval and expiry are commands on
/// the same instance, so exactly one of them wins.
#[derive(Debug, Policy)]
#[policy(sources(Transfer))]
pub struct TransferApprovalDeadline;

impl Reacts<Transfer> for TransferApprovalDeadline {
    fn reacts_to(event: &TransferEvent) -> bool {
        matches!(event, TransferEvent::Requested { needs_approval: true, .. })
    }

    async fn react(&self, cx: Effects, trigger: Trigger<Transfer>) {
        let expire = ExpireTransfer { transfer_id: trigger.source.id().into() };
        cx.schedule(expire, Due::after(APPROVAL_WINDOW)).await;
    }
}
