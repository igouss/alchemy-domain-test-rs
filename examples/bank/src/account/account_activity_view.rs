use super::{Account, AccountEvent};
use alchemy_domain_test::prelude::*;

/// An account's operational events, for support tooling, passed on unchanged.
#[derive(Debug)]
pub struct AccountActivity;

impl View for AccountActivity {
    const NAME: &'static str = "AccountActivity";
    type State = ();
    type Event = AccountEvent;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Account>();
    }
}

impl Folds<Account> for AccountActivity {
    fn emit(fold: &Fold<'_, Account>, (): &(), (): &()) -> Vec<AccountEvent> {
        match fold.event {
            AccountEvent::AccountFrozen { .. }
            | AccountEvent::AccountClosed
            | AccountEvent::OwnerChanged { .. }
            | AccountEvent::RefundStranded { .. }
            | AccountEvent::SettlementOnClosedAccount { .. } => vec![fold.event.clone()],
            _ => vec![],
        }
    }
}
