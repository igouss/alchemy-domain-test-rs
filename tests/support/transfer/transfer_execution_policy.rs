use super::{ExecuteTransfer, Transfer, TransferEvent, TransferInput};
use alchemy_domain_test::*;

/// Whenever a transfer is requested, execute it.
pub struct TransferExecution;

impl Policy for TransferExecution {
    const NAME: &'static str = "TransferExecution";
    type Source = Transfer;

    fn reacts_to(event: &TransferEvent) -> bool {
        matches!(event, TransferEvent::TransferRequested { .. })
    }

    // It awaits nothing, so it returns a future that is already ready.
    fn react(&self, cx: Effects, trigger: Trigger<Transfer>) -> impl Future<Output = ()> {
        if let TransferEvent::TransferRequested { from, to, amount } = trigger.event {
            cx.start::<ExecuteTransfer>(trigger.source.id(), TransferInput { from, to, amount });
        }
        std::future::ready(())
    }
}
