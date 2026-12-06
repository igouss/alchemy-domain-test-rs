use super::{Account, AccountEvent, FlagAccount, Score};
use alchemy_domain_test::prelude::*;

/// Whenever a large withdrawal happens, score it, and flag the account when it looks risky.
#[derive(Debug, Default)]
pub struct FraudScreening;

impl Policy for FraudScreening {
    const NAME: &'static str = "FraudScreening";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Account>();
    }
}

impl Reacts<Account> for FraudScreening {
    fn reacts_to(event: &AccountEvent) -> bool {
        matches!(event, AccountEvent::MoneyWithdrawn { amount, .. } if *amount >= 1000)
    }

    async fn react(&self, cx: Effects, trigger: Trigger<Account>) {
        let AccountEvent::MoneyWithdrawn { amount, .. } = trigger.event else {
            return;
        };
        let account_id = Str::from(trigger.source.id());
        if let Ok(scored) = cx
            .call(Score {
                account_id: account_id.clone(),
                amount,
            })
            .await
            && scored.risk > 80
        {
            let _ = cx
                .send(FlagAccount {
                    account_id,
                    risk: scored.risk,
                })
                .await;
        }
    }
}
