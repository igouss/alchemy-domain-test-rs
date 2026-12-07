use super::Refund;
use crate::account::{Account, AccountEvent};
use alchemy_domain_test::prelude::*;

/// Whenever money settles on a closed account, refund it.
#[derive(Debug)]
pub struct SettlementRefund;

impl Policy for SettlementRefund {
    const NAME: &'static str = "SettlementRefund";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Account>();
    }
}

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
