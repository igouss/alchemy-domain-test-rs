use super::{Account, AccountEvent};
use crate::{CurrentActor, Forbidden};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::read::{ReadRequest, ValidatesView};

/// An account's operational events, for support tooling, passed on
/// unchanged. Agents only.
#[derive(Debug)]
pub struct AccountActivity;

impl View for AccountActivity {
    const NAME: &'static str = "AccountActivity";
    type State = ();
    type Event = AccountEvent;
    type Context = CurrentActor;
    type Rejection = Forbidden;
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

impl ValidatesView<AccountActivity> for AccountActivity {
    fn validate(
        &self,
        read: &ReadRequest<'_, CurrentActor>,
        _: Option<&()>,
    ) -> Result<(), Forbidden> {
        match read.context() {
            CurrentActor::Agent(_) => Ok(()),
            _ => Err(Forbidden {
                reason: format!("{} of account activity is for agents", read.mode()).into(),
            }),
        }
    }
}
