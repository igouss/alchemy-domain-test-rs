use super::{ExecuteTransfer, Transfer, TransferEvent, TransferInput};
use alchemy_domain_test::prelude::*;

/// Whenever a transfer is requested, execute it.
#[derive(Debug, Default)]
pub struct TransferExecution;

impl Policy for TransferExecution {
    const NAME: &'static str = "TransferExecution";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Transfer>();
    }
}

impl Reacts<Transfer> for TransferExecution {
    fn reacts_to(event: &TransferEvent) -> bool {
        matches!(event, TransferEvent::TransferRequested { .. })
    }

    async fn react(&self, cx: Effects, trigger: Trigger<Transfer>) {
        if let TransferEvent::TransferRequested { from, to, amount } = trigger.event {
            cx.start::<ExecuteTransfer>(trigger.source.id(), TransferInput { from, to, amount })
                .await;
        }
    }
}
