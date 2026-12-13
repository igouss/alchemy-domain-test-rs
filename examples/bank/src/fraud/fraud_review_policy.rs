use super::{DailyOutflow, DailyOutflowExceeded, Score};
use crate::CurrentActor;
use crate::account::FreezeAccount;
use alchemy_domain_test::view::Emitted;
use alchemy_domain_test::{Effects, Policy, Reacts, Str, Trigger};

/// Whenever an account's daily outflow crosses the threshold, score it, and
/// freeze the account when it looks risky. Delivered again, it scores again, which changes
/// nothing, and the freeze it sends again is taken once.
#[derive(Debug, Policy)]
#[policy(sources(Emitted<DailyOutflow>))]
pub struct FraudReview;

impl Reacts<Emitted<DailyOutflow>> for FraudReview {
    fn reacts_to(_: &DailyOutflowExceeded) -> bool {
        true
    }

    async fn react(&self, cx: Effects, trigger: Trigger<Emitted<DailyOutflow>>) {
        let account_id = Str::from(trigger.source.id());
        let amount = trigger.event.total;
        let Ok(scored) = cx.call(Score { account_id: account_id.clone(), amount }).await else {
            return;
        };
        if scored.risk > 0.8 {
            let reason = Str::from(format!("fraud risk {}", scored.risk));
            // An account closed or gone meanwhile has nothing left to freeze.
            let _ = (cx.with(CurrentActor::System("FraudReview".into())))
                .send(FreezeAccount { account_id, reason })
                .await;
        }
    }
}
