use super::{Approval, ApprovalOutcome, ExecuteTransfer, Transfer, TransferEvent, TransferInput};
use alchemy_domain_test::prelude::*;

/// Starts an `ExecuteTransfer` run for every requested transfer, and passes
/// on what the Transfer decides about a large one: approved, or expired.
#[derive(Debug, Policy)]
#[policy(sources(Transfer))]
pub struct TransferExecution;

impl Reacts<Transfer> for TransferExecution {
    fn reacts_to(event: &TransferEvent) -> bool {
        !matches!(event, TransferEvent::TransferCompleted)
    }

    async fn react(&self, cx: Effects, trigger: Trigger<Transfer>) {
        let key = trigger.source.id();
        match trigger.event {
            TransferEvent::TransferRequested { from, to, amount, requested_by, needs_approval } => {
                let input = TransferInput { from, to, amount, requested_by, needs_approval };
                cx.start(ExecuteTransfer, key, input).await;
            }
            TransferEvent::TransferApproved { .. } => {
                cx.saga(ExecuteTransfer, key).await.signal(Approval, ApprovalOutcome::Approved);
            }
            // A transfer that expired waiting for approval; a run that
            // already ended ignores it.
            TransferEvent::TransferFailed { .. } => {
                cx.saga(ExecuteTransfer, key).await.signal(Approval, ApprovalOutcome::Expired);
            }
            TransferEvent::TransferCompleted => {}
        }
    }
}
