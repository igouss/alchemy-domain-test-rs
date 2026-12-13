use super::Refund;
use crate::account::{Account, AccountEvent};
use alchemy_domain_test::{Effects, Policy, Reacts, Trigger};

/// Whenever money settles on a closed account, refund it. Delivered again, it asks again: safe
/// only because the processor pays a settlement back once, by its id.
#[derive(Debug, Policy)]
#[policy(sources(Account))]
pub struct SettlementRefund;

impl Reacts<Account> for SettlementRefund {
    fn reacts_to(event: &AccountEvent) -> bool {
        matches!(event, AccountEvent::SettlementOnClosedAccount { .. })
    }

    async fn react(&self, cx: Effects, trigger: Trigger<Account>) {
        if let AccountEvent::SettlementOnClosedAccount { settlement_id, amount } = trigger.event {
            let Ok(_) = cx.call(Refund { settlement_id, amount }).await;
        }
    }
}
